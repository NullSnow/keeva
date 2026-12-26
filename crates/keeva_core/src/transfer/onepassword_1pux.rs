//! 1Password `.1pux` in-memory archive import adapter.

use std::io::Read;
use std::ops::Range;

use serde::Deserialize;
use zeroize::{Zeroize, Zeroizing};

use crate::template::{Template, TemplateFieldKind};

use super::types::{
    MAX_1PUX_DATA_JSON_BYTES, MAX_1PUX_SINGLE_ATTACHMENT_BYTES, MAX_1PUX_TOTAL_UNCOMPRESSED_BYTES,
    MAX_1PUX_ZIP_ENTRIES, MAX_IMPORT_ARCHIVE_BYTES, MAX_IMPORT_ENTRIES, REDACTED_SAMPLE,
    RawAttachment, RawImportSource, RawNamedField, RawRecord, RawValue, SlotId, SourceKind,
    SourceSlot, TargetSlot, TransferError, UnimportableReason,
};

const ZIP_LOCAL_HEADER_SIG: u32 = 0x0403_4b50;
const ZIP_CENTRAL_HEADER_SIG: u32 = 0x0201_4b50;
const ZIP_EOCD_SIG: u32 = 0x0605_4b50;
const ZIP_EOCD_MIN_LEN: usize = 22;
const ZIP_MAX_COMMENT_LEN: usize = 65_535;
const ZIP_CENTRAL_HEADER_MIN_LEN: usize = 46;
const ZIP_LOCAL_HEADER_MIN_LEN: usize = 30;
const ZIP_FLAG_ENCRYPTED: u16 = 0x0001;
const ZIP_FLAG_STRONG_ENCRYPTED: u16 = 0x0040;
const ZIP_METHOD_STORED: u16 = 0;
const ZIP_METHOD_DEFLATE: u16 = 8;
const ZIP64_EXTRA_HEADER_ID: u16 = 0x0001;
const ZIP64_U16_SENTINEL: u16 = 0xFFFF;
const ZIP64_U32_SENTINEL: u32 = 0xFFFF_FFFF;
const INITIAL_DEFLATE_CAPACITY_CAP: usize = 64 * 1024;

const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut idx = 0usize;
    while idx < 256 {
        let mut crc = idx as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if (crc & 1) != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[idx] = crc;
        idx += 1;
    }
    table
};

pub fn is_zip_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && matches!(
            &bytes[..4],
            [0x50, 0x4B, 0x03, 0x04] | [0x50, 0x4B, 0x05, 0x06] | [0x50, 0x4B, 0x07, 0x08]
        )
}

pub fn parse_onepassword_1pux(bytes: &[u8]) -> Result<RawImportSource, TransferError> {
    if bytes.is_empty() {
        return Err(TransferError::EmptySource);
    }
    if bytes.len() > MAX_IMPORT_ARCHIVE_BYTES {
        return Err(TransferError::TooLarge);
    }
    if !is_zip_magic(bytes) {
        return Err(TransferError::UnrecognizedFormat);
    }

    let mut zip = ZipIndex::parse(bytes)?;
    let export_data_idx = zip.find_unique_required("export.data")?;
    zip.validate_supported_methods()?;

    let export_data_bytes = zip.decompress_entry(
        export_data_idx,
        MAX_1PUX_DATA_JSON_BYTES,
        TransferError::TooLarge,
    )?;

    if let Some(attrs_idx) = zip.find_first("export.attributes") {
        let _ = zip.decompress_entry(
            attrs_idx,
            MAX_1PUX_DATA_JSON_BYTES,
            TransferError::ResourceLimit,
        )?;
    }

    let json_text = std::str::from_utf8(&export_data_bytes).map_err(|_| TransferError::NotUtf8)?;
    let json_body = json_text.strip_prefix('\u{FEFF}').unwrap_or(json_text);
    let mut root: ExportDataRoot =
        serde_json::from_str(json_body).map_err(|_| TransferError::Corrupted)?;

    extract_1pux_source(&mut root, &mut zip)
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        let lookup = ((crc ^ u32::from(byte)) & 0xFF) as usize;
        crc = CRC32_TABLE[lookup] ^ (crc >> 8);
    }
    !crc
}

fn read_u16_le(buf: &[u8], offset: usize) -> Result<u16, TransferError> {
    let slice: [u8; 2] = buf
        .get(offset..offset + 2)
        .ok_or(TransferError::Corrupted)?
        .try_into()
        .map_err(|_| TransferError::Corrupted)?;
    Ok(u16::from_le_bytes(slice))
}

fn read_u32_le(buf: &[u8], offset: usize) -> Result<u32, TransferError> {
    let slice: [u8; 4] = buf
        .get(offset..offset + 4)
        .ok_or(TransferError::Corrupted)?
        .try_into()
        .map_err(|_| TransferError::Corrupted)?;
    Ok(u32::from_le_bytes(slice))
}

fn read_u64_le(buf: &[u8], offset: usize) -> Result<u64, TransferError> {
    let slice: [u8; 8] = buf
        .get(offset..offset + 8)
        .ok_or(TransferError::Corrupted)?
        .try_into()
        .map_err(|_| TransferError::Corrupted)?;
    Ok(u64::from_le_bytes(slice))
}

struct ZipEntry {
    name: String,
    compression_method: u16,
    crc32: u32,
    uncompressed_size: usize,
    data_range: Range<usize>,
}

struct ZipIndex<'a> {
    archive: &'a [u8],
    entries: Vec<ZipEntry>,
    total_uncompressed: usize,
}

impl<'a> ZipIndex<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, TransferError> {
        if bytes.len() < ZIP_EOCD_MIN_LEN {
            return Err(TransferError::Corrupted);
        }

        let min_eocd = bytes
            .len()
            .saturating_sub(ZIP_EOCD_MIN_LEN + ZIP_MAX_COMMENT_LEN);
        let max_eocd = bytes.len() - ZIP_EOCD_MIN_LEN;
        let mut found_eocd = None;
        for pos in (min_eocd..=max_eocd).rev() {
            if read_u32_le(bytes, pos)? == ZIP_EOCD_SIG {
                let comment_len = usize::from(read_u16_le(bytes, pos + 20)?);
                if pos + ZIP_EOCD_MIN_LEN + comment_len == bytes.len() {
                    found_eocd = Some(pos);
                    break;
                }
            }
        }
        let eocd_pos = found_eocd.ok_or(TransferError::Corrupted)?;

        let disk_number = read_u16_le(bytes, eocd_pos + 4)?;
        let cd_start_disk = read_u16_le(bytes, eocd_pos + 6)?;
        let entries_on_disk = read_u16_le(bytes, eocd_pos + 8)?;
        let total_entries = read_u16_le(bytes, eocd_pos + 10)?;
        let cd_size_raw = read_u32_le(bytes, eocd_pos + 12)?;
        let cd_offset_raw = read_u32_le(bytes, eocd_pos + 16)?;

        if disk_number == ZIP64_U16_SENTINEL
            || cd_start_disk == ZIP64_U16_SENTINEL
            || entries_on_disk == ZIP64_U16_SENTINEL
            || total_entries == ZIP64_U16_SENTINEL
            || cd_size_raw == ZIP64_U32_SENTINEL
            || cd_offset_raw == ZIP64_U32_SENTINEL
        {
            return Err(TransferError::ResourceLimit);
        }
        if disk_number != 0 || cd_start_disk != 0 {
            return Err(TransferError::UnsupportedVersion);
        }
        if entries_on_disk != total_entries {
            return Err(TransferError::Corrupted);
        }

        let entry_count = usize::from(total_entries);
        if entry_count > MAX_1PUX_ZIP_ENTRIES {
            return Err(TransferError::ResourceLimit);
        }

        let cd_offset = usize::try_from(cd_offset_raw).map_err(|_| TransferError::ResourceLimit)?;
        let cd_size = usize::try_from(cd_size_raw).map_err(|_| TransferError::ResourceLimit)?;
        let cd_end = cd_offset
            .checked_add(cd_size)
            .ok_or(TransferError::Corrupted)?;
        if cd_end > eocd_pos {
            return Err(TransferError::Corrupted);
        }

        let mut entries = Vec::with_capacity(entry_count.min(256));
        let mut cursor = cd_offset;
        for _ in 0..entry_count {
            let header_end = cursor
                .checked_add(ZIP_CENTRAL_HEADER_MIN_LEN)
                .ok_or(TransferError::Corrupted)?;
            if header_end > cd_end || read_u32_le(bytes, cursor)? != ZIP_CENTRAL_HEADER_SIG {
                return Err(TransferError::Corrupted);
            }

            let flags = read_u16_le(bytes, cursor + 8)?;
            if (flags & (ZIP_FLAG_ENCRYPTED | ZIP_FLAG_STRONG_ENCRYPTED)) != 0 {
                return Err(TransferError::EncryptedExportUnsupported);
            }

            let compression_method = read_u16_le(bytes, cursor + 10)?;
            let crc32 = read_u32_le(bytes, cursor + 16)?;
            let compressed_raw = read_u32_le(bytes, cursor + 20)?;
            let uncompressed_raw = read_u32_le(bytes, cursor + 24)?;
            let name_len = usize::from(read_u16_le(bytes, cursor + 28)?);
            let extra_len = usize::from(read_u16_le(bytes, cursor + 30)?);
            let comment_len = usize::from(read_u16_le(bytes, cursor + 32)?);
            let disk_start = read_u16_le(bytes, cursor + 34)?;
            let local_offset_raw = read_u32_le(bytes, cursor + 42)?;

            let name_end = header_end
                .checked_add(name_len)
                .ok_or(TransferError::Corrupted)?;
            let extra_end = name_end
                .checked_add(extra_len)
                .ok_or(TransferError::Corrupted)?;
            let entry_end = extra_end
                .checked_add(comment_len)
                .ok_or(TransferError::Corrupted)?;
            if entry_end > cd_end {
                return Err(TransferError::Corrupted);
            }

            let (uncompressed_size, compressed_size, local_header_offset) = resolve_entry_bounds(
                uncompressed_raw,
                compressed_raw,
                local_offset_raw,
                disk_start,
                &bytes[name_end..extra_end],
            )?;

            let local_min_end = local_header_offset
                .checked_add(ZIP_LOCAL_HEADER_MIN_LEN)
                .ok_or(TransferError::Corrupted)?;
            if local_min_end > cd_offset
                || read_u32_le(bytes, local_header_offset)? != ZIP_LOCAL_HEADER_SIG
            {
                return Err(TransferError::Corrupted);
            }
            let local_flags = read_u16_le(bytes, local_header_offset + 6)?;
            if (local_flags & (ZIP_FLAG_ENCRYPTED | ZIP_FLAG_STRONG_ENCRYPTED)) != 0 {
                return Err(TransferError::EncryptedExportUnsupported);
            }
            let local_name_len = usize::from(read_u16_le(bytes, local_header_offset + 26)?);
            let local_extra_len = usize::from(read_u16_le(bytes, local_header_offset + 28)?);
            let data_start = local_min_end
                .checked_add(local_name_len)
                .and_then(|v| v.checked_add(local_extra_len))
                .ok_or(TransferError::Corrupted)?;
            let data_end = data_start
                .checked_add(compressed_size)
                .ok_or(TransferError::Corrupted)?;
            if data_end > cd_offset {
                return Err(TransferError::Corrupted);
            }

            let raw_name = &bytes[header_end..name_end];
            cursor = entry_end;
            if raw_name.ends_with(b"/") {
                continue;
            }
            let name = String::from_utf8_lossy(raw_name).into_owned();
            entries.push(ZipEntry {
                name,
                compression_method,
                crc32,
                uncompressed_size,
                data_range: data_start..data_end,
            });
        }

        if cursor != cd_end {
            return Err(TransferError::Corrupted);
        }

        Ok(Self {
            archive: bytes,
            entries,
            total_uncompressed: 0,
        })
    }

    fn find_unique_required(&self, target_name: &str) -> Result<usize, TransferError> {
        let mut matched = None;
        for (idx, entry) in self.entries.iter().enumerate() {
            if entry.name == target_name {
                if matched.is_some() {
                    return Err(TransferError::Corrupted);
                }
                matched = Some(idx);
            }
        }
        matched.ok_or(TransferError::UnrecognizedFormat)
    }

    fn find_first(&self, target_name: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.name == target_name)
    }

    fn find_attachment_entry(&self, document_id: &str, file_name: &str) -> Option<usize> {
        let doc_id = document_id.trim();
        let fname = file_name.trim();

        if !doc_id.is_empty() {
            if !fname.is_empty() {
                let exact_double = format!("files/{doc_id}__{fname}");
                if let Some(idx) = self.find_first(&exact_double) {
                    return Some(idx);
                }
            }
            let double_prefix = format!("files/{doc_id}__");
            if let Some(idx) = self
                .entries
                .iter()
                .position(|entry| entry.name.starts_with(&double_prefix))
            {
                return Some(idx);
            }
            let exact_id = format!("files/{doc_id}");
            if let Some(idx) = self.find_first(&exact_id) {
                return Some(idx);
            }
            let id_prefix = format!("files/{doc_id}");
            if let Some(idx) = self.entries.iter().position(|entry| {
                entry.name.starts_with(&id_prefix)
                    && entry.name[id_prefix.len()..].starts_with(['_', '/', '.'])
            }) {
                return Some(idx);
            }
            if let Some(idx) = self
                .entries
                .iter()
                .position(|entry| entry.name.starts_with(&id_prefix))
            {
                return Some(idx);
            }
        }

        if !fname.is_empty() {
            let exact_file = format!("files/{fname}");
            if let Some(idx) = self.find_first(&exact_file) {
                return Some(idx);
            }
        }

        None
    }

    fn validate_supported_methods(&self) -> Result<(), TransferError> {
        for entry in &self.entries {
            if !matches!(
                entry.compression_method,
                ZIP_METHOD_STORED | ZIP_METHOD_DEFLATE
            ) {
                return Err(TransferError::UnsupportedVersion);
            }
        }
        Ok(())
    }

    fn decompress_entry(
        &mut self,
        idx: usize,
        max_entry_bytes: usize,
        entry_limit_err: TransferError,
    ) -> Result<Zeroizing<Vec<u8>>, TransferError> {
        let compression_method = self.entries[idx].compression_method;
        let expected_crc = self.entries[idx].crc32;
        let declared_uncompressed = self.entries[idx].uncompressed_size;
        let data_range = self.entries[idx].data_range.clone();
        let compressed = &self.archive[data_range];
        let remaining_total =
            MAX_1PUX_TOTAL_UNCOMPRESSED_BYTES.saturating_sub(self.total_uncompressed);

        let out = match compression_method {
            ZIP_METHOD_STORED => {
                if compressed.len() > max_entry_bytes {
                    return Err(entry_limit_err);
                }
                if compressed.len() > remaining_total {
                    return Err(TransferError::ResourceLimit);
                }
                if compressed.len() != declared_uncompressed {
                    return Err(TransferError::Corrupted);
                }
                let mut buf = Zeroizing::new(Vec::with_capacity(compressed.len()));
                buf.extend_from_slice(compressed);
                buf
            }
            ZIP_METHOD_DEFLATE => {
                let read_cap = max_entry_bytes.min(remaining_total);
                let init_cap = declared_uncompressed
                    .min(INITIAL_DEFLATE_CAPACITY_CAP)
                    .min(read_cap);
                let mut buf = Zeroizing::new(Vec::with_capacity(init_cap));
                let take_limit = (read_cap as u64).saturating_add(1);
                let mut decoder = flate2::read::DeflateDecoder::new(compressed).take(take_limit);
                decoder
                    .read_to_end(&mut buf)
                    .map_err(|_| TransferError::Corrupted)?;
                if buf.len() > max_entry_bytes {
                    return Err(entry_limit_err);
                }
                if buf.len() > remaining_total {
                    return Err(TransferError::ResourceLimit);
                }
                if buf.len() != declared_uncompressed {
                    return Err(TransferError::Corrupted);
                }
                buf
            }
            _ => return Err(TransferError::UnsupportedVersion),
        };

        if crc32_ieee(&out) != expected_crc {
            return Err(TransferError::Corrupted);
        }
        self.total_uncompressed = self
            .total_uncompressed
            .checked_add(out.len())
            .ok_or(TransferError::ResourceLimit)?;
        Ok(out)
    }
}

fn resolve_entry_bounds(
    uncompressed_raw: u32,
    compressed_raw: u32,
    local_offset_raw: u32,
    disk_start: u16,
    extra: &[u8],
) -> Result<(usize, usize, usize), TransferError> {
    if disk_start == ZIP64_U16_SENTINEL {
        return Err(TransferError::ResourceLimit);
    }
    if disk_start != 0 {
        return Err(TransferError::UnsupportedVersion);
    }

    let need_uncompressed = uncompressed_raw == ZIP64_U32_SENTINEL;
    let need_compressed = compressed_raw == ZIP64_U32_SENTINEL;
    let need_offset = local_offset_raw == ZIP64_U32_SENTINEL;
    if !need_uncompressed && !need_compressed && !need_offset {
        let uncompressed =
            usize::try_from(uncompressed_raw).map_err(|_| TransferError::ResourceLimit)?;
        let compressed =
            usize::try_from(compressed_raw).map_err(|_| TransferError::ResourceLimit)?;
        let offset = usize::try_from(local_offset_raw).map_err(|_| TransferError::ResourceLimit)?;
        return Ok((uncompressed, compressed, offset));
    }

    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let header_id = read_u16_le(extra, pos)?;
        let block_len = usize::from(read_u16_le(extra, pos + 2)?);
        let block_end = pos
            .checked_add(4)
            .and_then(|v| v.checked_add(block_len))
            .ok_or(TransferError::Corrupted)?;
        if block_end > extra.len() {
            return Err(TransferError::Corrupted);
        }
        if header_id == ZIP64_EXTRA_HEADER_ID {
            let block = &extra[pos + 4..block_end];
            let mut bpos = 0usize;
            let uncompressed = if need_uncompressed {
                if bpos + 8 > block.len() {
                    return Err(TransferError::ResourceLimit);
                }
                let val = read_u64_le(block, bpos)?;
                bpos += 8;
                usize::try_from(val).map_err(|_| TransferError::ResourceLimit)?
            } else {
                usize::try_from(uncompressed_raw).map_err(|_| TransferError::ResourceLimit)?
            };
            let compressed = if need_compressed {
                if bpos + 8 > block.len() {
                    return Err(TransferError::ResourceLimit);
                }
                let val = read_u64_le(block, bpos)?;
                bpos += 8;
                usize::try_from(val).map_err(|_| TransferError::ResourceLimit)?
            } else {
                usize::try_from(compressed_raw).map_err(|_| TransferError::ResourceLimit)?
            };
            let offset = if need_offset {
                if bpos + 8 > block.len() {
                    return Err(TransferError::ResourceLimit);
                }
                let val = read_u64_le(block, bpos)?;
                usize::try_from(val).map_err(|_| TransferError::ResourceLimit)?
            } else {
                usize::try_from(local_offset_raw).map_err(|_| TransferError::ResourceLimit)?
            };
            return Ok((uncompressed, compressed, offset));
        }
        pos = block_end;
    }

    Err(TransferError::ResourceLimit)
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Deserialize)]
struct ExportDataRoot {
    accounts: Vec<OnePuxAccount>,
}

#[derive(Deserialize)]
struct OnePuxAccount {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    vaults: Vec<OnePuxVault>,
}

#[derive(Default, Deserialize)]
struct OnePuxVaultAttrs {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
}

#[derive(Deserialize)]
struct OnePuxVault {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    attrs: OnePuxVaultAttrs,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    items: Vec<OnePuxItem>,
}

#[derive(Deserialize)]
struct OnePuxItem {
    #[serde(
        default,
        rename = "categoryUuid",
        deserialize_with = "deserialize_null_default"
    )]
    category_uuid: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    state: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    overview: OnePuxOverview,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    details: OnePuxDetails,
}

#[derive(Default, Deserialize)]
struct OnePuxOverview {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    url: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    urls: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    tags: Vec<String>,
}

#[derive(Default, Deserialize)]
struct OnePuxDetails {
    #[serde(
        default,
        rename = "loginFields",
        deserialize_with = "deserialize_null_default"
    )]
    login_fields: Vec<OnePuxLoginField>,
    #[serde(
        default,
        rename = "notesPlain",
        deserialize_with = "deserialize_null_default"
    )]
    notes_plain: Zeroizing<String>,
    #[serde(default)]
    notes: Option<Zeroizing<String>>,
    #[serde(default)]
    password: Option<Zeroizing<String>>,
    #[serde(default, rename = "documentAttributes")]
    document_attributes: Option<OnePuxFileRef>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    sections: Vec<OnePuxSection>,
    #[serde(default)]
    passkeys: Option<serde_json::Value>,
}

#[derive(Default, Deserialize)]
struct OnePuxLoginField {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    value: Zeroizing<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: String,
    #[serde(
        default,
        rename = "fieldType",
        deserialize_with = "deserialize_null_default"
    )]
    field_type: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    designation: String,
}

#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
struct OnePuxFileRef {
    #[serde(
        default,
        rename = "fileName",
        deserialize_with = "deserialize_null_default"
    )]
    file_name: String,
    #[serde(
        default,
        rename = "documentId",
        deserialize_with = "deserialize_null_default"
    )]
    document_id: String,
}

#[derive(Default, Deserialize)]
struct OnePuxSection {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    fields: Vec<OnePuxSectionField>,
}

#[derive(Default, Deserialize)]
struct OnePuxSectionField {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: String,
    #[serde(default)]
    value: serde_json::Value,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OnePuxSlotKind {
    Vault,
    Title,
    Username,
    Password,
    Url,
    ExtraUrls,
    Totp,
    CreditCard,
    Identity,
    Server,
    Notes,
    Tags,
    Archived,
    SectionFields,
    SectionConcealed,
    Files,
    PasskeyUnimportable,
    UnbundledFiles,
}

impl OnePuxSlotKind {
    const COUNT: usize = 18;

    const ALL: [Self; Self::COUNT] = [
        Self::Vault,
        Self::Title,
        Self::Username,
        Self::Password,
        Self::Url,
        Self::ExtraUrls,
        Self::Totp,
        Self::CreditCard,
        Self::Identity,
        Self::Server,
        Self::Notes,
        Self::Tags,
        Self::Archived,
        Self::SectionFields,
        Self::SectionConcealed,
        Self::Files,
        Self::PasskeyUnimportable,
        Self::UnbundledFiles,
    ];

    const fn index(self) -> usize {
        match self {
            Self::Vault => 0,
            Self::Title => 1,
            Self::Username => 2,
            Self::Password => 3,
            Self::Url => 4,
            Self::ExtraUrls => 5,
            Self::Totp => 6,
            Self::CreditCard => 7,
            Self::Identity => 8,
            Self::Server => 9,
            Self::Notes => 10,
            Self::Tags => 11,
            Self::Archived => 12,
            Self::SectionFields => 13,
            Self::SectionConcealed => 14,
            Self::Files => 15,
            Self::PasskeyUnimportable => 16,
            Self::UnbundledFiles => 17,
        }
    }

    const fn source_name(self) -> &'static str {
        match self {
            Self::Vault => "vault",
            Self::Title => "title",
            Self::Username => "username",
            Self::Password => "password",
            Self::Url => "url",
            Self::ExtraUrls => "urls",
            Self::Totp => "totp",
            Self::CreditCard => "creditCard",
            Self::Identity => "identity",
            Self::Server => "server",
            Self::Notes => "notes",
            Self::Tags => "tags",
            Self::Archived => "archived",
            Self::SectionFields => "sections.fields",
            Self::SectionConcealed => "sections.concealed",
            Self::Files => "files/*",
            Self::PasskeyUnimportable => "passkey",
            Self::UnbundledFiles => "files",
        }
    }

    const fn default_target(self) -> TargetSlot {
        match self {
            Self::Vault => TargetSlot::GroupPath,
            Self::Title => TargetSlot::Title,
            Self::Username => TargetSlot::Username,
            Self::Password => TargetSlot::Password,
            Self::Url => TargetSlot::Url,
            Self::ExtraUrls => TargetSlot::CustomPlain,
            Self::Totp => TargetSlot::Totp,
            Self::CreditCard => TargetSlot::BankCardFields,
            Self::Identity => TargetSlot::IdentityFields,
            Self::Server => TargetSlot::ServerFields,
            Self::Notes => TargetSlot::Notes,
            Self::Tags | Self::Archived => TargetSlot::Tags,
            Self::SectionFields => TargetSlot::CustomPlain,
            Self::SectionConcealed => TargetSlot::CustomProtected,
            Self::Files => TargetSlot::AttachmentBundle,
            Self::PasskeyUnimportable | Self::UnbundledFiles => TargetSlot::Ignore,
        }
    }

    const fn source_secret(self) -> bool {
        matches!(
            self,
            Self::Password
                | Self::Totp
                | Self::CreditCard
                | Self::Identity
                | Self::Server
                | Self::SectionConcealed
        )
    }

    fn allowed_targets(self) -> Vec<TargetSlot> {
        match self {
            Self::CreditCard => vec![
                TargetSlot::BankCardFields,
                TargetSlot::CustomProtected,
                TargetSlot::CustomPlain,
                TargetSlot::Notes,
                TargetSlot::Ignore,
            ],
            Self::Identity => vec![
                TargetSlot::IdentityFields,
                TargetSlot::CustomProtected,
                TargetSlot::CustomPlain,
                TargetSlot::Notes,
                TargetSlot::Ignore,
            ],
            Self::Server => vec![
                TargetSlot::ServerFields,
                TargetSlot::CustomProtected,
                TargetSlot::CustomPlain,
                TargetSlot::Notes,
                TargetSlot::Ignore,
            ],
            Self::Files => vec![TargetSlot::AttachmentBundle, TargetSlot::Ignore],
            Self::PasskeyUnimportable | Self::UnbundledFiles => Vec::new(),
            _ => TargetSlot::SCALAR_TARGETS.to_vec(),
        }
    }
}

#[derive(Default)]
struct SlotTracker {
    appeared: bool,
    sample: Option<Zeroizing<String>>,
}

struct PendingRecord {
    record_label: String,
    template_hint: Option<Template>,
    values: Vec<(OnePuxSlotKind, RawValue)>,
}

impl PendingRecord {
    fn emit(
        &mut self,
        trackers: &mut [SlotTracker; OnePuxSlotKind::COUNT],
        kind: OnePuxSlotKind,
        value: RawValue,
        sample: Option<Zeroizing<String>>,
    ) {
        let tracker = &mut trackers[kind.index()];
        tracker.appeared = true;
        if tracker.sample.is_none()
            && let Some(candidate) = sample
        {
            if !candidate.trim().is_empty() {
                tracker.sample = Some(candidate);
            } else if kind.source_secret() && !candidate.is_empty() {
                tracker.sample = Some(Zeroizing::new(REDACTED_SAMPLE.to_owned()));
            }
        }
        self.values.push((kind, value));
    }
}

fn category_to_template(category_uuid: &str) -> Template {
    match category_uuid.trim() {
        "001" | "005" => Template::Login,
        "002" => Template::BankCard,
        "003" | "006" => Template::SecureNote,
        "004" => Template::Identity,
        "106" | "110" | "114" => Template::Server,
        _ => Template::Login,
    }
}

fn extract_1pux_source(
    root: &mut ExportDataRoot,
    zip: &mut ZipIndex<'_>,
) -> Result<RawImportSource, TransferError> {
    let mut raw_item_count = 0usize;
    for account in &root.accounts {
        for vault in &account.vaults {
            raw_item_count = raw_item_count.saturating_add(vault.items.len());
            if raw_item_count > MAX_IMPORT_ENTRIES {
                return Err(TransferError::TooManyItems);
            }
        }
    }

    let mut trackers: [SlotTracker; OnePuxSlotKind::COUNT] = Default::default();
    let mut pending_records = Vec::new();
    let mut first_bundled_file_name: Option<String> = None;
    let mut total_bundled_files = 0usize;
    let mut unbundled_attachment_count = 0usize;
    let mut missing_passkey_count = 0usize;

    for account in &mut root.accounts {
        for vault in &mut account.vaults {
            let vault_name = if !vault.attrs.name.trim().is_empty() {
                vault.attrs.name.trim().to_owned()
            } else {
                vault.name.trim().to_owned()
            };

            for item in &mut vault.items {
                if item.state.trim().eq_ignore_ascii_case("trashed") {
                    continue;
                }

                let record_index = pending_records.len() + 1;
                if record_index > MAX_IMPORT_ENTRIES {
                    return Err(TransferError::TooManyItems);
                }

                let template = category_to_template(&item.category_uuid);
                let mut record = PendingRecord {
                    record_label: format!("条目 #{record_index}"),
                    template_hint: Some(template),
                    values: Vec::new(),
                };

                if !vault_name.is_empty() {
                    record.emit(
                        &mut trackers,
                        OnePuxSlotKind::Vault,
                        RawValue::GroupSegments(vec![vault_name.clone()]),
                        Some(Zeroizing::new(vault_name.clone())),
                    );
                }

                let title = item.overview.title.trim();
                if !title.is_empty() {
                    record.emit(
                        &mut trackers,
                        OnePuxSlotKind::Title,
                        RawValue::Text(Zeroizing::new(title.to_owned())),
                        Some(Zeroizing::new(title.to_owned())),
                    );
                }

                extract_item_body(
                    item,
                    zip,
                    &mut record,
                    &mut trackers,
                    &mut first_bundled_file_name,
                    &mut total_bundled_files,
                    &mut unbundled_attachment_count,
                    &mut missing_passkey_count,
                )?;

                pending_records.push(record);
            }
        }
    }

    if pending_records.is_empty() {
        return Err(TransferError::EmptySource);
    }

    if total_bundled_files > 0
        && let Some(first_name) = first_bundled_file_name
    {
        let sample_text = if total_bundled_files == 1 {
            first_name
        } else {
            format!("{first_name} 等 {total_bundled_files} 个文件")
        };
        trackers[OnePuxSlotKind::Files.index()].sample = Some(Zeroizing::new(sample_text));
    }

    if missing_passkey_count > 0 {
        trackers[OnePuxSlotKind::PasskeyUnimportable.index()].appeared = true;
    }
    if unbundled_attachment_count > 0 {
        trackers[OnePuxSlotKind::UnbundledFiles.index()].appeared = true;
    }

    let mut slots = Vec::new();
    let mut slot_ids: [Option<SlotId>; OnePuxSlotKind::COUNT] = [None; OnePuxSlotKind::COUNT];
    for kind in OnePuxSlotKind::ALL {
        let tracker = &mut trackers[kind.index()];
        if !tracker.appeared {
            continue;
        }
        let slot_id = SlotId(u16::try_from(slots.len()).map_err(|_| TransferError::ResourceLimit)?);
        slot_ids[kind.index()] = Some(slot_id);
        let unimportable = match kind {
            OnePuxSlotKind::PasskeyUnimportable => {
                Some(UnimportableReason::PasskeyMissingPrivateKey {
                    count: missing_passkey_count,
                })
            }
            OnePuxSlotKind::UnbundledFiles => Some(UnimportableReason::AttachmentNotBundled {
                count: unbundled_attachment_count,
            }),
            _ => None,
        };
        slots.push(SourceSlot {
            id: slot_id,
            source_name: kind.source_name().to_owned(),
            column_index: None,
            raw_sample: tracker.sample.take(),
            source_secret: kind.source_secret(),
            default_target: kind.default_target(),
            allowed_targets: kind.allowed_targets(),
            unimportable,
        });
    }

    if slots.is_empty() {
        return Err(TransferError::EmptySource);
    }

    let records = pending_records
        .into_iter()
        .map(|pending| {
            let values = pending
                .values
                .into_iter()
                .filter_map(|(kind, raw_val)| slot_ids[kind.index()].map(|id| (id, raw_val)))
                .collect();
            RawRecord {
                record_label: pending.record_label,
                template_hint: pending.template_hint,
                values,
            }
        })
        .collect();

    Ok(RawImportSource {
        kind: SourceKind::OnePassword1Pux,
        slots,
        records,
        csv_table: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn extract_item_body(
    item: &mut OnePuxItem,
    zip: &mut ZipIndex<'_>,
    record: &mut PendingRecord,
    trackers: &mut [SlotTracker; OnePuxSlotKind::COUNT],
    first_bundled_file_name: &mut Option<String>,
    total_bundled_files: &mut usize,
    unbundled_attachment_count: &mut usize,
    missing_passkey_count: &mut usize,
) -> Result<(), TransferError> {
    let category = item.category_uuid.trim();
    let mut username: Option<Zeroizing<String>> = None;
    let mut password: Option<Zeroizing<String>> = None;
    let mut totp: Option<Zeroizing<String>> = None;
    let mut plain_fields: Vec<RawNamedField> = Vec::new();
    let mut concealed_fields: Vec<RawNamedField> = Vec::new();
    let mut file_refs: Vec<OnePuxFileRef> = Vec::new();

    if let Some(ref passkeys_val) = item.details.passkeys {
        match passkeys_val {
            serde_json::Value::Array(arr) => {
                *missing_passkey_count = missing_passkey_count.saturating_add(arr.len());
            }
            serde_json::Value::Object(map) if !map.is_empty() => {
                *missing_passkey_count = missing_passkey_count.saturating_add(1);
            }
            _ => {}
        }
    }

    for lf in &mut item.details.login_fields {
        let val = std::mem::take(&mut lf.value);
        let designation = lf.designation.trim();
        if designation.eq_ignore_ascii_case("username") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                if username.is_none() {
                    username = Some(Zeroizing::new(trimmed.to_owned()));
                } else {
                    plain_fields.push(RawNamedField {
                        key: non_empty_label(&lf.name, &lf.id, "Username"),
                        value: Zeroizing::new(trimmed.to_owned()),
                        protected: false,
                        template_kind: None,
                    });
                }
            }
        } else if designation.eq_ignore_ascii_case("password") {
            if !val.is_empty() {
                if password.is_none() {
                    password = Some(val);
                } else if password.as_ref() != Some(&val) {
                    concealed_fields.push(RawNamedField {
                        key: non_empty_label(&lf.name, &lf.id, "Password"),
                        value: val,
                        protected: true,
                        template_kind: None,
                    });
                }
            }
        } else if lf.field_type.trim().eq_ignore_ascii_case("P") {
            if !val.is_empty() {
                concealed_fields.push(RawNamedField {
                    key: non_empty_label(&lf.name, &lf.id, "Password"),
                    value: val,
                    protected: true,
                    template_kind: None,
                });
            }
        } else {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                plain_fields.push(RawNamedField {
                    key: non_empty_label(&lf.name, &lf.id, "Field"),
                    value: Zeroizing::new(trimmed.to_owned()),
                    protected: false,
                    template_kind: None,
                });
            }
        }
    }

    if let Some(top_pw) = item.details.password.take()
        && !top_pw.is_empty()
    {
        if password.is_none() {
            password = Some(top_pw);
        } else if password.as_ref() != Some(&top_pw) {
            concealed_fields.push(RawNamedField {
                key: "Password".to_owned(),
                value: top_pw,
                protected: true,
                template_kind: None,
            });
        }
    }

    if let Some(doc_attr) = item.details.document_attributes.take()
        && (!doc_attr.document_id.trim().is_empty() || !doc_attr.file_name.trim().is_empty())
    {
        file_refs.push(doc_attr);
    }

    let distinct_urls = collect_distinct_urls(&item.overview);

    let has_explicit_public_key_field = matches!(category, "106" | "110" | "114")
        && item.details.sections.iter().any(|sec| {
            sec.fields.iter().any(|f| {
                let id_n = normalize_ascii_key(&f.id);
                let title_n = normalize_ascii_key(&f.title);
                id_n == "publickey" || title_n == "publickey"
            })
        });

    let mut credit_card_fields: Vec<RawNamedField> = Vec::new();
    let mut has_cardholder = false;
    let mut has_card_number = false;
    let mut has_expiry = false;
    let mut has_cvv = false;

    let mut identity_fields: Vec<RawNamedField> = Vec::new();
    let mut id_first_name: Option<String> = None;
    let mut id_middle_name: Option<String> = None;
    let mut id_last_name: Option<String> = None;
    let mut id_explicit_full_name: Option<String> = None;
    let mut has_id_number = false;
    let mut has_birth_date = false;

    let mut server_fields: Vec<RawNamedField> = Vec::new();
    let mut has_server_host = false;
    let mut has_server_port = false;
    let mut has_server_private_key = false;

    for section in &mut item.details.sections {
        let sec_name = section.name.clone();
        let sec_title = section.title.clone();
        for field in &mut section.fields {
            let parsed = parse_section_field_value(&sec_name, &sec_title, field);
            match parsed {
                ParsedFieldValue::Empty => continue,
                ParsedFieldValue::PasskeyPlaceholder => {
                    *missing_passkey_count = missing_passkey_count.saturating_add(1);
                    continue;
                }
                ParsedFieldValue::File(fref) => {
                    if !file_refs.contains(&fref) {
                        file_refs.push(fref);
                    }
                    continue;
                }
                ParsedFieldValue::Totp(secret) => {
                    if totp.is_none() {
                        totp = Some(secret);
                    } else {
                        concealed_fields.push(RawNamedField {
                            key: section_field_label(&sec_title, field, "TOTP"),
                            value: secret,
                            protected: true,
                            template_kind: None,
                        });
                    }
                    continue;
                }
                other => match category {
                    "002" => route_credit_card_field(
                        &sec_title,
                        field,
                        other,
                        &mut credit_card_fields,
                        &mut plain_fields,
                        &mut concealed_fields,
                        &mut has_cardholder,
                        &mut has_card_number,
                        &mut has_expiry,
                        &mut has_cvv,
                    ),
                    "004" => route_identity_field(
                        &sec_title,
                        field,
                        other,
                        &mut identity_fields,
                        &mut id_first_name,
                        &mut id_middle_name,
                        &mut id_last_name,
                        &mut id_explicit_full_name,
                        &mut has_id_number,
                        &mut has_birth_date,
                    ),
                    "106" | "110" | "114" => route_server_field(
                        &sec_title,
                        field,
                        other,
                        has_explicit_public_key_field,
                        &mut username,
                        &mut password,
                        &mut server_fields,
                        &mut has_server_host,
                        &mut has_server_port,
                        &mut has_server_private_key,
                    ),
                    _ => route_generic_section_field(
                        &sec_title,
                        field,
                        other,
                        &mut plain_fields,
                        &mut concealed_fields,
                    ),
                },
            }
        }
    }

    if category == "004" {
        let full_name = if let Some(explicit) = id_explicit_full_name {
            explicit
        } else {
            [id_first_name, id_middle_name, id_last_name]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        if !full_name.is_empty() {
            identity_fields.insert(
                0,
                RawNamedField {
                    key: TemplateFieldKind::FullName.storage_key().to_owned(),
                    value: Zeroizing::new(full_name),
                    protected: false,
                    template_kind: Some(TemplateFieldKind::FullName),
                },
            );
        }
    }

    if let Some(user) = username {
        let sample = Zeroizing::new(user.as_str().to_owned());
        record.emit(
            trackers,
            OnePuxSlotKind::Username,
            RawValue::Text(user),
            Some(sample),
        );
    }

    if let Some(pw) = password {
        let sample = Zeroizing::new(pw.as_str().to_owned());
        record.emit(
            trackers,
            OnePuxSlotKind::Password,
            RawValue::Text(pw),
            Some(sample),
        );
    }

    if let Some(primary_url) = distinct_urls.first() {
        record.emit(
            trackers,
            OnePuxSlotKind::Url,
            RawValue::Text(Zeroizing::new(primary_url.clone())),
            Some(Zeroizing::new(primary_url.clone())),
        );
    }

    if distinct_urls.len() > 1 {
        let extra_sample = Zeroizing::new(distinct_urls[1].clone());
        let extra_fields = distinct_urls[1..]
            .iter()
            .enumerate()
            .map(|(idx, u)| RawNamedField {
                key: format!("URL {}", idx + 2),
                value: Zeroizing::new(u.clone()),
                protected: false,
                template_kind: None,
            })
            .collect();
        record.emit(
            trackers,
            OnePuxSlotKind::ExtraUrls,
            RawValue::NamedFields(extra_fields),
            Some(extra_sample),
        );
    }

    if let Some(totp_val) = totp {
        let sample = Zeroizing::new(totp_val.as_str().to_owned());
        record.emit(
            trackers,
            OnePuxSlotKind::Totp,
            RawValue::Text(totp_val),
            Some(sample),
        );
    }

    if !credit_card_fields.is_empty() {
        let sample = first_named_field_sample(&credit_card_fields);
        record.emit(
            trackers,
            OnePuxSlotKind::CreditCard,
            RawValue::NamedFields(credit_card_fields),
            sample,
        );
    }

    if !identity_fields.is_empty() {
        let sample = first_named_field_sample(&identity_fields);
        record.emit(
            trackers,
            OnePuxSlotKind::Identity,
            RawValue::NamedFields(identity_fields),
            sample,
        );
    }

    if !server_fields.is_empty() {
        let sample = first_named_field_sample(&server_fields);
        record.emit(
            trackers,
            OnePuxSlotKind::Server,
            RawValue::NamedFields(server_fields),
            sample,
        );
    }

    let notes_val = if !item.details.notes_plain.trim().is_empty() {
        Some(std::mem::take(&mut item.details.notes_plain))
    } else {
        item.details.notes.take().filter(|n| !n.trim().is_empty())
    };
    if let Some(notes) = notes_val {
        let sample_line = first_non_empty_line(&notes);
        record.emit(
            trackers,
            OnePuxSlotKind::Notes,
            RawValue::Text(notes),
            Some(Zeroizing::new(sample_line)),
        );
    }

    let mut clean_tags = Vec::new();
    for tag in &item.overview.tags {
        let trimmed = tag.trim();
        if !trimmed.is_empty() && !clean_tags.iter().any(|existing| existing == trimmed) {
            clean_tags.push(trimmed.to_owned());
        }
    }
    if !clean_tags.is_empty() {
        let sample = Zeroizing::new(clean_tags.join(", "));
        record.emit(
            trackers,
            OnePuxSlotKind::Tags,
            RawValue::Tags(clean_tags),
            Some(sample),
        );
    }

    if item.state.trim().eq_ignore_ascii_case("archived") {
        record.emit(
            trackers,
            OnePuxSlotKind::Archived,
            RawValue::Tags(vec!["已归档".to_owned()]),
            Some(Zeroizing::new("已归档".to_owned())),
        );
    }

    if !plain_fields.is_empty() {
        let sample = first_plain_named_sample(&plain_fields);
        record.emit(
            trackers,
            OnePuxSlotKind::SectionFields,
            RawValue::NamedFields(plain_fields),
            sample,
        );
    }

    if !concealed_fields.is_empty() {
        let sample = first_named_field_sample(&concealed_fields);
        record.emit(
            trackers,
            OnePuxSlotKind::SectionConcealed,
            RawValue::NamedFields(concealed_fields),
            sample,
        );
    }

    if !file_refs.is_empty() {
        let mut attachments = Vec::new();
        let mut seen_entry_indices = Vec::new();
        for fref in &file_refs {
            if let Some(entry_idx) = zip.find_attachment_entry(&fref.document_id, &fref.file_name) {
                if seen_entry_indices.contains(&entry_idx) {
                    continue;
                }
                seen_entry_indices.push(entry_idx);
                let name = sanitize_attachment_name(
                    &fref.file_name,
                    &fref.document_id,
                    &zip.entries[entry_idx].name,
                );
                let bytes = zip.decompress_entry(
                    entry_idx,
                    MAX_1PUX_SINGLE_ATTACHMENT_BYTES,
                    TransferError::ResourceLimit,
                )?;
                if first_bundled_file_name.is_none() {
                    *first_bundled_file_name = Some(name.clone());
                }
                *total_bundled_files = total_bundled_files.saturating_add(1);
                attachments.push(RawAttachment { name, bytes });
            } else {
                *unbundled_attachment_count = unbundled_attachment_count.saturating_add(1);
            }
        }
        if !attachments.is_empty() {
            let sample = Zeroizing::new(attachments[0].name.clone());
            record.emit(
                trackers,
                OnePuxSlotKind::Files,
                RawValue::Attachments(attachments),
                Some(sample),
            );
        }
    }

    Ok(())
}

enum ParsedFieldValue {
    Empty,
    PasskeyPlaceholder,
    File(OnePuxFileRef),
    Totp(Zeroizing<String>),
    CreditCardNumber(Zeroizing<String>),
    CreditCardType(Zeroizing<String>),
    MonthYear(Zeroizing<String>),
    Date(Zeroizing<String>),
    SshKey {
        private_key: Zeroizing<String>,
        metadata_public_key: Option<Zeroizing<String>>,
    },
    Text {
        value: Zeroizing<String>,
        concealed: bool,
    },
}

impl ParsedFieldValue {
    fn into_text_and_concealed(self) -> (Zeroizing<String>, bool, Option<Zeroizing<String>>) {
        match self {
            Self::CreditCardNumber(v) => (v, true, None),
            Self::CreditCardType(v) | Self::MonthYear(v) | Self::Date(v) => (v, false, None),
            Self::SshKey {
                private_key,
                metadata_public_key,
            } => (private_key, true, metadata_public_key),
            Self::Text { value, concealed } => (value, concealed, None),
            Self::Totp(v) => (v, true, None),
            Self::Empty | Self::PasskeyPlaceholder | Self::File(_) => {
                (Zeroizing::new(String::new()), false, None)
            }
        }
    }
}

fn parse_section_field_value(
    section_name: &str,
    section_title: &str,
    field: &mut OnePuxSectionField,
) -> ParsedFieldValue {
    let id_lower = field.id.trim().to_ascii_lowercase();
    let title_lower = field.title.trim().to_ascii_lowercase();
    let sec_name_lower = section_name.trim().to_ascii_lowercase();
    let sec_title_lower = section_title.trim().to_ascii_lowercase();

    if let serde_json::Value::Object(ref map) = field.value
        && map.keys().any(|k| {
            matches!(
                k.to_ascii_lowercase().as_str(),
                "passkey" | "fido2" | "webauthn" | "passkeymetadata"
            )
        })
    {
        return ParsedFieldValue::PasskeyPlaceholder;
    }

    let has_concrete_secret_or_file = field.value.as_object().is_some_and(|map| {
        map.contains_key("concealed")
            || map.contains_key("totp")
            || map.contains_key("file")
            || map.contains_key("sshKey")
    });

    if !has_concrete_secret_or_file {
        let id_is_passkey = matches!(id_lower.as_str(), "passkey" | "fido2" | "webauthn")
            || id_lower.starts_with("passkey_")
            || id_lower.starts_with("fido2_");
        let section_is_passkey = matches!(
            sec_name_lower.as_str(),
            "passkey" | "passkeys" | "fido2" | "webauthn"
        ) || matches!(sec_title_lower.as_str(), "passkey" | "passkeys");
        if id_is_passkey
            || (section_is_passkey
                && (title_lower == "passkey"
                    || id_lower.contains("passkey")
                    || field.value.is_null()
                    || field
                        .value
                        .as_object()
                        .is_some_and(serde_json::Map::is_empty)))
        {
            return ParsedFieldValue::PasskeyPlaceholder;
        }
    }

    let raw_val = std::mem::take(&mut field.value);
    match raw_val {
        serde_json::Value::Null => ParsedFieldValue::Empty,
        serde_json::Value::String(s) => {
            if s.trim().is_empty() {
                ParsedFieldValue::Empty
            } else {
                ParsedFieldValue::Text {
                    value: Zeroizing::new(s.trim().to_owned()),
                    concealed: false,
                }
            }
        }
        serde_json::Value::Number(num) => ParsedFieldValue::Text {
            value: Zeroizing::new(num.to_string()),
            concealed: false,
        },
        serde_json::Value::Bool(b) => ParsedFieldValue::Text {
            value: Zeroizing::new(b.to_string()),
            concealed: false,
        },
        serde_json::Value::Array(_) => ParsedFieldValue::Empty,
        serde_json::Value::Object(mut map) => {
            if let Some(file_val) = map.remove("file") {
                let file_name = file_val
                    .get("fileName")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                let document_id = file_val
                    .get("documentId")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if file_name.is_empty() && document_id.is_empty() {
                    return ParsedFieldValue::Empty;
                }
                return ParsedFieldValue::File(OnePuxFileRef {
                    file_name,
                    document_id,
                });
            }

            if let Some(serde_json::Value::String(mut s)) = map.remove("totp") {
                let trimmed = s.trim().to_owned();
                s.zeroize();
                return if trimmed.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::Totp(Zeroizing::new(trimmed))
                };
            }

            if let Some(serde_json::Value::String(s)) = map.remove("concealed") {
                return if s.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::Text {
                        value: Zeroizing::new(s),
                        concealed: true,
                    }
                };
            }

            if let Some(serde_json::Value::String(mut s)) = map.remove("creditCardNumber") {
                let trimmed = s.trim().to_owned();
                s.zeroize();
                return if trimmed.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::CreditCardNumber(Zeroizing::new(trimmed))
                };
            }

            if let Some(serde_json::Value::String(s)) = map.remove("creditCardType") {
                let trimmed = s.trim();
                return if trimmed.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::CreditCardType(Zeroizing::new(trimmed.to_owned()))
                };
            }

            if let Some(my_val) = map.remove("monthYear") {
                let formatted = format_month_year(&my_val);
                return if formatted.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::MonthYear(Zeroizing::new(formatted))
                };
            }

            if let Some(date_val) = map.remove("date") {
                let formatted = format_date_value(&date_val);
                return if formatted.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::Date(Zeroizing::new(formatted))
                };
            }

            if let Some(ssh_val) = map.remove("sshKey") {
                return parse_ssh_key_value(ssh_val);
            }

            if let Some(email_val) = map.remove("email") {
                let extracted = match email_val {
                    serde_json::Value::String(s) => s.trim().to_owned(),
                    serde_json::Value::Object(m) => m
                        .get("email_address")
                        .or_else(|| m.get("email"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_owned(),
                    _ => String::new(),
                };
                return if extracted.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::Text {
                        value: Zeroizing::new(extracted),
                        concealed: false,
                    }
                };
            }

            if let Some(addr_val) = map.remove("address") {
                let extracted = match addr_val {
                    serde_json::Value::String(s) => s.trim().to_owned(),
                    serde_json::Value::Object(m) => ["street", "city", "state", "zip", "country"]
                        .into_iter()
                        .filter_map(|key| m.get(key).and_then(serde_json::Value::as_str))
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(", "),
                    _ => String::new(),
                };
                return if extracted.is_empty() {
                    ParsedFieldValue::Empty
                } else {
                    ParsedFieldValue::Text {
                        value: Zeroizing::new(extracted),
                        concealed: false,
                    }
                };
            }

            for key in ["string", "url", "phone", "gender", "menu", "reference"] {
                if let Some(serde_json::Value::String(s)) = map.remove(key) {
                    let trimmed = s.trim();
                    return if trimmed.is_empty() {
                        ParsedFieldValue::Empty
                    } else {
                        ParsedFieldValue::Text {
                            value: Zeroizing::new(trimmed.to_owned()),
                            concealed: false,
                        }
                    };
                }
            }

            for (key, val) in map {
                if let Some(extracted) = stringify_unknown_json_value(val) {
                    let key_lower = key.to_ascii_lowercase();
                    let concealed = key_lower.contains("secret")
                        || key_lower.contains("password")
                        || key_lower.contains("concealed")
                        || key_lower.contains("private");
                    return ParsedFieldValue::Text {
                        value: extracted,
                        concealed,
                    };
                }
            }

            ParsedFieldValue::Empty
        }
    }
}

fn parse_ssh_key_value(ssh_val: serde_json::Value) -> ParsedFieldValue {
    match ssh_val {
        serde_json::Value::String(s) => {
            if s.trim().is_empty() {
                ParsedFieldValue::Empty
            } else {
                ParsedFieldValue::SshKey {
                    private_key: Zeroizing::new(s),
                    metadata_public_key: None,
                }
            }
        }
        serde_json::Value::Object(mut ssh_map) => {
            let private_key = ssh_map
                .remove("privateKey")
                .or_else(|| ssh_map.remove("private_key"))
                .and_then(|v| match v {
                    serde_json::Value::String(s) => Some(Zeroizing::new(s)),
                    _ => None,
                })
                .unwrap_or_default();
            let metadata_public_key = ssh_map
                .get("metadata")
                .and_then(|m| m.get("publicKey").or_else(|| m.get("public_key")))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| Zeroizing::new(s.to_owned()));

            if !private_key.trim().is_empty() {
                ParsedFieldValue::SshKey {
                    private_key,
                    metadata_public_key,
                }
            } else if let Some(pub_key) = metadata_public_key {
                ParsedFieldValue::Text {
                    value: pub_key,
                    concealed: false,
                }
            } else {
                ParsedFieldValue::Empty
            }
        }
        _ => ParsedFieldValue::Empty,
    }
}

fn stringify_unknown_json_value(val: serde_json::Value) -> Option<Zeroizing<String>> {
    match val {
        serde_json::Value::String(s) => {
            if s.trim().is_empty() {
                None
            } else {
                Some(Zeroizing::new(s))
            }
        }
        serde_json::Value::Number(n) => Some(Zeroizing::new(n.to_string())),
        serde_json::Value::Bool(b) => Some(Zeroizing::new(b.to_string())),
        serde_json::Value::Object(map) => {
            let parts: Vec<String> = map
                .into_values()
                .filter_map(|v| match v {
                    serde_json::Value::String(s) if !s.trim().is_empty() => {
                        Some(s.trim().to_owned())
                    }
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .collect();
            if parts.is_empty() {
                None
            } else {
                Some(Zeroizing::new(parts.join(", ")))
            }
        }
        serde_json::Value::Null | serde_json::Value::Array(_) => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn route_credit_card_field(
    section_title: &str,
    field: &OnePuxSectionField,
    parsed: ParsedFieldValue,
    credit_card_fields: &mut Vec<RawNamedField>,
    plain_fields: &mut Vec<RawNamedField>,
    concealed_fields: &mut Vec<RawNamedField>,
    has_cardholder: &mut bool,
    has_card_number: &mut bool,
    has_expiry: &mut bool,
    has_cvv: &mut bool,
) {
    let id_norm = normalize_ascii_key(&field.id);
    let title_norm = normalize_ascii_key(&field.title);
    let is_cc_number_kind = matches!(parsed, ParsedFieldValue::CreditCardNumber(_));
    let is_cc_type_kind = matches!(parsed, ParsedFieldValue::CreditCardType(_));
    let is_month_year_kind = matches!(parsed, ParsedFieldValue::MonthYear(_));
    let (value, concealed, _) = parsed.into_text_and_concealed();

    if !*has_cardholder
        && matches_any(
            &id_norm,
            &title_norm,
            &["cardholder", "cardholdername", "nameoncard"],
        )
    {
        *has_cardholder = true;
        credit_card_fields.push(RawNamedField {
            key: TemplateFieldKind::Cardholder.storage_key().to_owned(),
            value,
            protected: false,
            template_kind: Some(TemplateFieldKind::Cardholder),
        });
        return;
    }

    if !*has_card_number
        && (is_cc_number_kind
            || id_norm == "number"
            || matches_any(
                &id_norm,
                &title_norm,
                &["ccnum", "creditcardnumber", "cardnumber"],
            ))
    {
        *has_card_number = true;
        credit_card_fields.push(RawNamedField {
            key: TemplateFieldKind::CardNumber.storage_key().to_owned(),
            value,
            protected: true,
            template_kind: Some(TemplateFieldKind::CardNumber),
        });
        return;
    }

    let is_valid_from = id_norm == "validfrom" || title_norm == "validfrom";
    if !*has_expiry
        && !is_valid_from
        && (is_month_year_kind
            || matches_any(
                &id_norm,
                &title_norm,
                &["expiry", "exp", "expiration", "expirydate"],
            ))
    {
        *has_expiry = true;
        let normalized_expiry = if is_month_year_kind {
            value
        } else {
            Zeroizing::new(format_month_year_str(&value))
        };
        credit_card_fields.push(RawNamedField {
            key: TemplateFieldKind::ExpiryDate.storage_key().to_owned(),
            value: normalized_expiry,
            protected: false,
            template_kind: Some(TemplateFieldKind::ExpiryDate),
        });
        return;
    }

    if !*has_cvv
        && matches_any(
            &id_norm,
            &title_norm,
            &["cvv", "cvc", "csc", "verificationnumber", "securitycode"],
        )
    {
        *has_cvv = true;
        credit_card_fields.push(RawNamedField {
            key: TemplateFieldKind::SecurityCode.storage_key().to_owned(),
            value,
            protected: true,
            template_kind: Some(TemplateFieldKind::SecurityCode),
        });
        return;
    }

    if matches_any(&id_norm, &title_norm, &["pin"]) {
        credit_card_fields.push(RawNamedField {
            key: section_field_label(section_title, field, "PIN"),
            value,
            protected: true,
            template_kind: None,
        });
        return;
    }

    if is_cc_type_kind
        || is_valid_from
        || matches_any(
            &id_norm,
            &title_norm,
            &[
                "type",
                "creditcardtype",
                "cardtype",
                "bank",
                "issuingbank",
                "issuenumber",
            ],
        )
    {
        let fallback = if is_cc_type_kind || id_norm == "type" {
            "Card Type"
        } else if id_norm == "bank" {
            "Bank"
        } else {
            "Field"
        };
        credit_card_fields.push(RawNamedField {
            key: section_field_label(section_title, field, fallback),
            value,
            protected: concealed,
            template_kind: None,
        });
        return;
    }

    let key = section_field_label(section_title, field, "Field");
    if concealed {
        concealed_fields.push(RawNamedField {
            key,
            value,
            protected: true,
            template_kind: None,
        });
    } else {
        plain_fields.push(RawNamedField {
            key,
            value,
            protected: false,
            template_kind: None,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn route_identity_field(
    section_title: &str,
    field: &OnePuxSectionField,
    parsed: ParsedFieldValue,
    identity_fields: &mut Vec<RawNamedField>,
    first_name: &mut Option<String>,
    middle_name: &mut Option<String>,
    last_name: &mut Option<String>,
    explicit_full_name: &mut Option<String>,
    has_id_number: &mut bool,
    has_birth_date: &mut bool,
) {
    let id_norm = normalize_ascii_key(&field.id);
    let title_norm = normalize_ascii_key(&field.title);
    let is_date_kind = matches!(parsed, ParsedFieldValue::Date(_));
    let (value, concealed, _) = parsed.into_text_and_concealed();

    if first_name.is_none() && matches_any(&id_norm, &title_norm, &["firstname", "givenname"]) {
        *first_name = Some(value.trim().to_owned());
        return;
    }
    if middle_name.is_none()
        && matches_any(
            &id_norm,
            &title_norm,
            &["initial", "middlename", "middleinitial"],
        )
    {
        *middle_name = Some(value.trim().to_owned());
        return;
    }
    if last_name.is_none()
        && matches_any(
            &id_norm,
            &title_norm,
            &["lastname", "surname", "familyname"],
        )
    {
        *last_name = Some(value.trim().to_owned());
        return;
    }
    if explicit_full_name.is_none() && matches_any(&id_norm, &title_norm, &["fullname"]) {
        *explicit_full_name = Some(value.trim().to_owned());
        return;
    }

    if matches_any(
        &id_norm,
        &title_norm,
        &[
            "number",
            "ssn",
            "socialsecuritynumber",
            "passport",
            "passportnumber",
            "identificationnumber",
            "idnumber",
            "nationalid",
            "licensenumber",
        ],
    ) {
        if !*has_id_number {
            *has_id_number = true;
            identity_fields.push(RawNamedField {
                key: TemplateFieldKind::IdNumber.storage_key().to_owned(),
                value,
                protected: true,
                template_kind: Some(TemplateFieldKind::IdNumber),
            });
        } else {
            identity_fields.push(RawNamedField {
                key: section_field_label(section_title, field, "ID"),
                value,
                protected: true,
                template_kind: None,
            });
        }
        return;
    }

    if matches_any(&id_norm, &title_norm, &["birthdate", "dob", "dateofbirth"]) {
        let formatted = if is_date_kind {
            value
        } else {
            Zeroizing::new(format_date_str(&value))
        };
        if !*has_birth_date {
            *has_birth_date = true;
            identity_fields.push(RawNamedField {
                key: TemplateFieldKind::BirthDate.storage_key().to_owned(),
                value: formatted,
                protected: false,
                template_kind: Some(TemplateFieldKind::BirthDate),
            });
        } else {
            identity_fields.push(RawNamedField {
                key: section_field_label(section_title, field, "Birth Date"),
                value: formatted,
                protected: false,
                template_kind: None,
            });
        }
        return;
    }

    identity_fields.push(RawNamedField {
        key: section_field_label(section_title, field, "Field"),
        value,
        protected: concealed,
        template_kind: None,
    });
}

#[allow(clippy::too_many_arguments)]
fn route_server_field(
    section_title: &str,
    field: &OnePuxSectionField,
    parsed: ParsedFieldValue,
    has_explicit_public_key_field: bool,
    username: &mut Option<Zeroizing<String>>,
    password: &mut Option<Zeroizing<String>>,
    server_fields: &mut Vec<RawNamedField>,
    has_host: &mut bool,
    has_port: &mut bool,
    has_private_key: &mut bool,
) {
    let id_norm = normalize_ascii_key(&field.id);
    let title_norm = normalize_ascii_key(&field.title);
    let is_ssh_key_kind = matches!(parsed, ParsedFieldValue::SshKey { .. });
    let (value, concealed, metadata_public_key) = parsed.into_text_and_concealed();

    if matches_any(
        &id_norm,
        &title_norm,
        &["username", "user", "adminconsoleusername"],
    ) {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            if username.is_none() {
                *username = Some(Zeroizing::new(trimmed.to_owned()));
            } else {
                server_fields.push(RawNamedField {
                    key: section_field_label(section_title, field, "Username"),
                    value: Zeroizing::new(trimmed.to_owned()),
                    protected: false,
                    template_kind: None,
                });
            }
        }
        return;
    }

    if matches_any(&id_norm, &title_norm, &["password", "adminconsolepassword"]) {
        if !value.is_empty() {
            if password.is_none() {
                *password = Some(value);
            } else {
                server_fields.push(RawNamedField {
                    key: section_field_label(section_title, field, "Password"),
                    value,
                    protected: true,
                    template_kind: None,
                });
            }
        }
        return;
    }

    if !*has_host
        && matches_any(
            &id_norm,
            &title_norm,
            &["hostname", "host", "url", "ip", "ipaddress"],
        )
    {
        *has_host = true;
        server_fields.push(RawNamedField {
            key: TemplateFieldKind::Host.storage_key().to_owned(),
            value,
            protected: false,
            template_kind: Some(TemplateFieldKind::Host),
        });
        return;
    }

    if !*has_port && matches_any(&id_norm, &title_norm, &["port"]) {
        *has_port = true;
        server_fields.push(RawNamedField {
            key: TemplateFieldKind::Port.storage_key().to_owned(),
            value,
            protected: false,
            template_kind: Some(TemplateFieldKind::Port),
        });
        return;
    }

    if !*has_private_key
        && (is_ssh_key_kind || matches_any(&id_norm, &title_norm, &["privatekey", "sshkey"]))
    {
        *has_private_key = true;
        server_fields.push(RawNamedField {
            key: TemplateFieldKind::PrivateKey.storage_key().to_owned(),
            value,
            protected: true,
            template_kind: Some(TemplateFieldKind::PrivateKey),
        });
        if let Some(pub_key) = metadata_public_key
            && !has_explicit_public_key_field
        {
            server_fields.push(RawNamedField {
                key: "Public Key".to_owned(),
                value: pub_key,
                protected: false,
                template_kind: None,
            });
        }
        return;
    }

    let is_passphrase = matches_any(&id_norm, &title_norm, &["passphrase"]);
    server_fields.push(RawNamedField {
        key: section_field_label(section_title, field, "Field"),
        value,
        protected: concealed || is_passphrase,
        template_kind: None,
    });
    if let Some(pub_key) = metadata_public_key
        && !has_explicit_public_key_field
    {
        server_fields.push(RawNamedField {
            key: "Public Key".to_owned(),
            value: pub_key,
            protected: false,
            template_kind: None,
        });
    }
}

fn route_generic_section_field(
    section_title: &str,
    field: &OnePuxSectionField,
    parsed: ParsedFieldValue,
    plain_fields: &mut Vec<RawNamedField>,
    concealed_fields: &mut Vec<RawNamedField>,
) {
    let (value, concealed, metadata_public_key) = parsed.into_text_and_concealed();
    let key = section_field_label(section_title, field, "Field");
    if concealed {
        concealed_fields.push(RawNamedField {
            key,
            value,
            protected: true,
            template_kind: None,
        });
    } else {
        plain_fields.push(RawNamedField {
            key,
            value,
            protected: false,
            template_kind: None,
        });
    }
    if let Some(pub_key) = metadata_public_key {
        plain_fields.push(RawNamedField {
            key: "Public Key".to_owned(),
            value: pub_key,
            protected: false,
            template_kind: None,
        });
    }
}

fn collect_distinct_urls(overview: &OnePuxOverview) -> Vec<String> {
    let mut urls = Vec::new();
    let primary = overview.url.trim();
    if !primary.is_empty() {
        urls.push(primary.to_owned());
    }
    for entry in &overview.urls {
        let candidate = match entry {
            serde_json::Value::String(s) => Some(s.trim()),
            serde_json::Value::Object(map) => map
                .get("url")
                .or_else(|| map.get("href"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim),
            _ => None,
        };
        if let Some(u) = candidate
            && !u.is_empty()
            && !urls.iter().any(|existing| existing == u)
        {
            urls.push(u.to_owned());
        }
    }
    urls
}

fn normalize_ascii_key(raw: &str) -> String {
    raw.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn matches_any(id_norm: &str, title_norm: &str, targets: &[&str]) -> bool {
    targets
        .iter()
        .any(|target| id_norm == *target || title_norm == *target)
}

fn non_empty_label(primary: &str, secondary: &str, fallback: &str) -> String {
    if !primary.trim().is_empty() {
        primary.trim().to_owned()
    } else if !secondary.trim().is_empty() {
        secondary.trim().to_owned()
    } else {
        fallback.to_owned()
    }
}

fn section_field_label(section_title: &str, field: &OnePuxSectionField, fallback: &str) -> String {
    if !field.title.trim().is_empty() {
        field.title.trim().to_owned()
    } else if !field.id.trim().is_empty() {
        field.id.trim().to_owned()
    } else if !section_title.trim().is_empty() {
        section_title.trim().to_owned()
    } else {
        fallback.to_owned()
    }
}

fn first_non_empty_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_else(|| text.trim())
        .to_owned()
}

fn first_named_field_sample(fields: &[RawNamedField]) -> Option<Zeroizing<String>> {
    fields.iter().find_map(|f| {
        let line = first_non_empty_line(&f.value);
        if !line.is_empty() {
            Some(Zeroizing::new(line))
        } else if !f.value.is_empty() {
            Some(Zeroizing::new(REDACTED_SAMPLE.to_owned()))
        } else {
            None
        }
    })
}

fn first_plain_named_sample(fields: &[RawNamedField]) -> Option<Zeroizing<String>> {
    fields.iter().find_map(|f| {
        let line = first_non_empty_line(&f.value);
        if line.is_empty() {
            None
        } else if f.key.trim().is_empty() {
            Some(Zeroizing::new(line))
        } else {
            Some(Zeroizing::new(format!("{}: {line}", f.key.trim())))
        }
    })
}

fn sanitize_attachment_name(file_name: &str, document_id: &str, zip_entry_name: &str) -> String {
    let from_zip = zip_entry_name
        .strip_prefix("files/")
        .unwrap_or(zip_entry_name);
    let from_zip_after_id = if !document_id.trim().is_empty() {
        let prefix = format!("{}__", document_id.trim());
        from_zip.strip_prefix(&prefix).unwrap_or(from_zip)
    } else {
        from_zip
    };

    for candidate in [file_name.trim(), document_id.trim(), from_zip_after_id] {
        let cleaned = clean_basename(candidate);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    "attachment".to_owned()
}

fn clean_basename(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or("");
    let cleaned: String = base.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    if matches!(trimmed, "" | "." | "..") {
        String::new()
    } else {
        trimmed.to_owned()
    }
}

fn format_month_year_u64(val: u64) -> Option<String> {
    if (190_001..=999_912).contains(&val) {
        let year = val / 100;
        let month = val % 100;
        if (1..=12).contains(&month) {
            return Some(format!("{month:02}/{year:04}"));
        }
    }
    None
}

fn format_month_year_str(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 6
        && trimmed.bytes().all(|b| b.is_ascii_digit())
        && let Ok(num) = trimmed.parse::<u64>()
        && let Some(formatted) = format_month_year_u64(num)
    {
        return formatted;
    }
    if let Some((year, month_raw)) = trimmed.split_once('-')
        && year.len() == 4
        && year.bytes().all(|b| b.is_ascii_digit())
        && (1..=2).contains(&month_raw.len())
        && month_raw.bytes().all(|b| b.is_ascii_digit())
        && let Ok(month) = month_raw.parse::<u32>()
        && (1..=12).contains(&month)
    {
        return format!("{month:02}/{year}");
    }
    trimmed.to_owned()
}

fn format_month_year(val: &serde_json::Value) -> String {
    match val {
        serde_json::Value::Number(num) => {
            if let Some(u) = num.as_u64() {
                format_month_year_u64(u).unwrap_or_else(|| u.to_string())
            } else {
                num.to_string()
            }
        }
        serde_json::Value::String(s) => format_month_year_str(s),
        _ => String::new(),
    }
}

fn format_date_value(val: &serde_json::Value) -> String {
    match val {
        serde_json::Value::Number(num) => {
            if let Some(secs) = num.as_i64() {
                format_unix_date_utc(secs)
            } else if let Some(f) = num.as_f64()
                && f.is_finite()
                && (i64::MIN as f64..=i64::MAX as f64).contains(&f)
            {
                format_unix_date_utc(f as i64)
            } else {
                String::new()
            }
        }
        serde_json::Value::String(s) => format_date_str(s),
        _ => String::new(),
    }
}

fn format_date_str(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let is_signed_int = trimmed
        .strip_prefix('-')
        .unwrap_or(trimmed)
        .bytes()
        .all(|b| b.is_ascii_digit());
    if is_signed_int && let Ok(num) = trimmed.parse::<i64>() {
        if (19_000_101..=21_991_231).contains(&num) {
            let year = num / 10_000;
            let month = (num / 100) % 100;
            let day = num % 100;
            if (1..=12).contains(&month) && (1..=31).contains(&day) {
                return format!("{year:04}-{month:02}-{day:02}");
            }
        }
        return format_unix_date_utc(num);
    }
    trimmed.to_owned()
}

fn format_unix_date_utc(epoch_secs: i64) -> String {
    let days = epoch_secs.div_euclid(86_400);
    let Some(z) = days.checked_add(719_468) else {
        return epoch_secs.to_string();
    };
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    if (-9_999..=99_999).contains(&year) {
        format!("{year:04}-{month:02}-{day:02}")
    } else {
        epoch_secs.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::DeflateEncoder};

    use super::*;

    struct TestZipEntry<'a> {
        name: &'a str,
        payload: &'a [u8],
        method: u16,
        flags: u16,
        crc32_override: Option<u32>,
        uncompressed_size_override: Option<u32>,
        raw_compressed_override: Option<Vec<u8>>,
    }

    impl<'a> TestZipEntry<'a> {
        fn stored(name: &'a str, payload: &'a [u8]) -> Self {
            Self {
                name,
                payload,
                method: ZIP_METHOD_STORED,
                flags: 0,
                crc32_override: None,
                uncompressed_size_override: None,
                raw_compressed_override: None,
            }
        }

        fn deflated(name: &'a str, payload: &'a [u8]) -> Self {
            Self {
                name,
                payload,
                method: ZIP_METHOD_DEFLATE,
                flags: 0,
                crc32_override: None,
                uncompressed_size_override: None,
                raw_compressed_override: None,
            }
        }
    }

    fn build_zip(entries: &[TestZipEntry<'_>], comment: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();

        for entry in entries {
            let local_offset = u32::try_from(out.len()).expect("local offset fits u32");
            let crc = entry
                .crc32_override
                .unwrap_or_else(|| crc32_ieee(entry.payload));
            let uncompressed_len = entry.uncompressed_size_override.unwrap_or_else(|| {
                u32::try_from(entry.payload.len()).expect("uncompressed fits u32")
            });

            let compressed_bytes = if let Some(ref raw_override) = entry.raw_compressed_override {
                raw_override.clone()
            } else if entry.method == ZIP_METHOD_DEFLATE {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
                encoder
                    .write_all(entry.payload)
                    .expect("deflate write succeeds");
                encoder.finish().expect("deflate finish succeeds")
            } else {
                entry.payload.to_vec()
            };
            let compressed_len =
                u32::try_from(compressed_bytes.len()).expect("compressed fits u32");
            let name_bytes = entry.name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).expect("name len fits u16");

            let (local_crc, local_comp, local_uncomp) = if (entry.flags & 0x0008) != 0 {
                (0u32, 0u32, 0u32)
            } else {
                (crc, compressed_len, uncompressed_len)
            };

            out.extend_from_slice(&ZIP_LOCAL_HEADER_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&entry.flags.to_le_bytes());
            out.extend_from_slice(&entry.method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&local_crc.to_le_bytes());
            out.extend_from_slice(&local_comp.to_le_bytes());
            out.extend_from_slice(&local_uncomp.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&compressed_bytes);

            cd.extend_from_slice(&ZIP_CENTRAL_HEADER_SIG.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&entry.flags.to_le_bytes());
            cd.extend_from_slice(&entry.method.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&compressed_len.to_le_bytes());
            cd.extend_from_slice(&uncompressed_len.to_le_bytes());
            cd.extend_from_slice(&name_len.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }

        let cd_offset = u32::try_from(out.len()).expect("cd offset fits u32");
        let cd_size = u32::try_from(cd.len()).expect("cd size fits u32");
        let entry_count = u16::try_from(entries.len()).expect("entry count fits u16");
        let comment_len = u16::try_from(comment.len()).expect("comment fits u16");

        out.extend_from_slice(&cd);
        out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&entry_count.to_le_bytes());
        out.extend_from_slice(&entry_count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&comment_len.to_le_bytes());
        out.extend_from_slice(comment);
        out
    }

    fn slot_by_name<'a>(source: &'a RawImportSource, name: &str) -> &'a SourceSlot {
        source
            .slots
            .iter()
            .find(|s| s.source_name == name)
            .unwrap_or_else(|| panic!("missing expected SourceSlot {name}"))
    }

    fn record_value<'a>(
        source: &'a RawImportSource,
        record: &'a RawRecord,
        slot_name: &str,
    ) -> &'a RawValue {
        let slot = slot_by_name(source, slot_name);
        &record
            .values
            .iter()
            .find(|(id, _)| *id == slot.id)
            .unwrap_or_else(|| {
                panic!(
                    "record {} missing value for slot {slot_name}",
                    record.record_label
                )
            })
            .1
    }

    #[test]
    fn crc32_matches_ieee_802_3_standard_vector() {
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn zip_magic_recognizes_zip_headers_only() {
        assert!(is_zip_magic(b"PK\x03\x04rest"));
        assert!(is_zip_magic(b"PK\x05\x06\x00\x00"));
        assert!(!is_zip_magic(b"PK\x03"));
        assert!(!is_zip_magic(b"{\"accounts\":[]}"));
        assert!(!is_zip_magic(&[
            0x03, 0xd9, 0xa2, 0x9a, 0x67, 0xfb, 0x4b, 0xb5
        ]));
    }

    #[test]
    fn parses_full_1pux_across_vaults_templates_attachments_and_passkey_placeholders() {
        let export_data = serde_json::json!({
            "accounts": [
                {
                    "attrs": { "accountName": "Synthetic Team" },
                    "vaults": [
                        {
                            "attrs": { "name": "Personal" },
                            "items": [
                                {
                                    "uuid": "item-login-1",
                                    "categoryUuid": "001",
                                    "state": "active",
                                    "overview": {
                                        "title": "Acme Portal",
                                        "url": "https://acme.example.com",
                                        "urls": [
                                            { "label": "main", "url": "https://acme.example.com" },
                                            { "label": "sso", "url": "https://sso.acme.example.com" },
                                            { "label": "api", "url": "https://api.acme.example.com" }
                                        ],
                                        "tags": ["work", "cloud", "work"]
                                    },
                                    "details": {
                                        "loginFields": [
                                            {
                                                "value": "alice@example.com",
                                                "name": "username",
                                                "fieldType": "T",
                                                "designation": "username"
                                            },
                                            {
                                                "value": "synthetic-login-pw-01",
                                                "name": "password",
                                                "fieldType": "P",
                                                "designation": "password"
                                            }
                                        ],
                                        "notesPlain": "Primary login notes\nLine two",
                                        "sections": [
                                            {
                                                "title": "Security",
                                                "name": "sec_1",
                                                "fields": [
                                                    {
                                                        "title": "One-Time Password",
                                                        "id": "TOTP_1",
                                                        "value": { "totp": "otpauth://totp/Acme:alice?secret=JBSWY3DPEHPK3PXP" }
                                                    },
                                                    {
                                                        "title": "Environment",
                                                        "id": "env",
                                                        "value": { "string": "Staging" }
                                                    },
                                                    {
                                                        "title": "Recovery Token",
                                                        "id": "rec_tok",
                                                        "value": { "concealed": "synthetic-recovery-token" }
                                                    },
                                                    {
                                                        "title": "Passkey",
                                                        "id": "passkey_1",
                                                        "value": { "passkey": { "rpId": "acme.example.com", "username": "alice" } }
                                                    }
                                                ]
                                            }
                                        ]
                                    }
                                },
                                {
                                    "uuid": "item-trashed",
                                    "categoryUuid": "001",
                                    "state": "trashed",
                                    "overview": { "title": "Deleted Item" },
                                    "details": {}
                                },
                                {
                                    "uuid": "item-card",
                                    "categoryUuid": "002",
                                    "state": "archived",
                                    "overview": { "title": "Travel Card" },
                                    "details": {
                                        "sections": [
                                            {
                                                "title": "",
                                                "name": "",
                                                "fields": [
                                                    { "title": "cardholder name", "id": "cardholder", "value": { "string": "Alice Example" } },
                                                    { "title": "type", "id": "type", "value": { "creditCardType": "visa" } },
                                                    { "title": "number", "id": "ccnum", "value": { "creditCardNumber": "4111000000001111" } },
                                                    { "title": "verification number", "id": "cvv", "value": { "concealed": "987" } },
                                                    { "title": "expiry date", "id": "expiry", "value": { "monthYear": 202812 } },
                                                    { "title": "valid from", "id": "validFrom", "value": { "monthYear": 202401 } }
                                                ]
                                            },
                                            {
                                                "title": "Additional Details",
                                                "name": "details",
                                                "fields": [
                                                    { "title": "Issuing Bank", "id": "bank", "value": { "string": "Synthetic Bank" } },
                                                    { "title": "PIN", "id": "pin", "value": { "concealed": "4321" } }
                                                ]
                                            }
                                        ]
                                    }
                                },
                                {
                                    "uuid": "item-identity",
                                    "categoryUuid": "004",
                                    "state": "active",
                                    "overview": { "title": "Alice Identity" },
                                    "details": {
                                        "sections": [
                                            {
                                                "title": "Identification",
                                                "name": "name",
                                                "fields": [
                                                    { "title": "first name", "id": "firstname", "value": { "string": "Alice" } },
                                                    { "title": "initial", "id": "initial", "value": { "string": "Q." } },
                                                    { "title": "last name", "id": "lastname", "value": { "string": "Example" } },
                                                    { "title": "birth date", "id": "birthdate", "value": { "date": 643161600 } },
                                                    { "title": "social security number", "id": "ssn", "value": { "concealed": "000-00-0000" } }
                                                ]
                                            },
                                            {
                                                "title": "Address",
                                                "name": "address",
                                                "fields": [
                                                    {
                                                        "title": "address",
                                                        "id": "address",
                                                        "value": {
                                                            "address": {
                                                                "street": "100 Main St",
                                                                "city": "Metropolis",
                                                                "state": "CA",
                                                                "zip": "90210",
                                                                "country": "US"
                                                            }
                                                        }
                                                    },
                                                    {
                                                        "title": "email",
                                                        "id": "email",
                                                        "value": { "email": { "email_address": "alice@id.example.com" } }
                                                    }
                                                ]
                                            }
                                        ]
                                    }
                                }
                            ]
                        },
                        {
                            "attrs": { "name": "Infra" },
                            "items": [
                                {
                                    "uuid": "item-server",
                                    "categoryUuid": "114",
                                    "state": "active",
                                    "overview": { "title": "Bastion SSH" },
                                    "details": {
                                        "sections": [
                                            {
                                                "title": "SSH",
                                                "name": "ssh",
                                                "fields": [
                                                    { "title": "Host", "id": "hostname", "value": { "string": "10.0.0.42" } },
                                                    { "title": "Port", "id": "port", "value": { "string": "2222" } },
                                                    { "title": "Username", "id": "username", "value": { "string": "deploy" } },
                                                    { "title": "Admin Password", "id": "admin_console_password", "value": { "concealed": "synthetic-srv-pw" } },
                                                    {
                                                        "title": "private key",
                                                        "id": "private_key",
                                                        "value": {
                                                            "sshKey": {
                                                                "privateKey": "-----BEGIN SYNTHETIC KEY-----\nabc\n-----END SYNTHETIC KEY-----",
                                                                "metadata": { "publicKey": "ssh-ed25519 AAAAC3NzaSynthetic" }
                                                            }
                                                        }
                                                    }
                                                ]
                                            }
                                        ]
                                    }
                                },
                                {
                                    "uuid": "item-doc",
                                    "categoryUuid": "006",
                                    "state": "active",
                                    "overview": { "title": "Architecture Spec" },
                                    "details": {
                                        "notesPlain": "Attached binary diagram",
                                        "documentAttributes": {
                                            "fileName": "../diagram.bin",
                                            "documentId": "doc_alpha"
                                        },
                                        "sections": [
                                            {
                                                "title": "Attachments",
                                                "name": "att",
                                                "fields": [
                                                    {
                                                        "title": "Checksum File",
                                                        "id": "f2",
                                                        "value": {
                                                            "file": {
                                                                "fileName": "notes.txt",
                                                                "documentId": "doc_beta"
                                                            }
                                                        }
                                                    }
                                                ]
                                            }
                                        ]
                                    }
                                },
                                {
                                    "uuid": "item-pw-only",
                                    "categoryUuid": "005",
                                    "state": "active",
                                    "overview": { "title": "WiFiPSK" },
                                    "details": {
                                        "password": "synthetic-standalone-pw"
                                    }
                                }
                            ]
                        }
                    ]
                }
            ]
        });

        let export_json = serde_json::to_vec(&export_data).expect("serialize export.data");
        let binary_attachment: Vec<u8> = vec![0x00, 0xFF, 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A];
        let text_attachment = b"synthetic attachment payload\n";

        let mut streaming_doc =
            TestZipEntry::deflated("files/doc_alpha__diagram.bin", &binary_attachment);
        streaming_doc.flags = 0x0008;

        let zip_bytes = build_zip(
            &[
                TestZipEntry::stored("export.attributes", br#"{"version":3}"#),
                TestZipEntry::deflated("export.data", &export_json),
                streaming_doc,
                TestZipEntry::stored("files/doc_beta__notes.txt", text_attachment),
                TestZipEntry::deflated("unused/ignored.bin", &[0xAA; 128]),
            ],
            b"PK\x05\x06fake-eocd-inside-comment",
        );

        let source = parse_onepassword_1pux(&zip_bytes).expect("parse valid 1pux");
        assert_eq!(source.kind, SourceKind::OnePassword1Pux);
        assert!(source.csv_table.is_none());
        assert_eq!(source.records.len(), 6);
        assert_eq!(source.records[0].record_label, "条目 #1");
        assert_eq!(source.records[5].record_label, "条目 #6");

        for secret_slot_name in [
            "password",
            "totp",
            "creditCard",
            "identity",
            "server",
            "sections.concealed",
        ] {
            let slot = slot_by_name(&source, secret_slot_name);
            assert!(slot.source_secret);
            assert_eq!(
                slot.display_sample(slot.default_target).as_deref(),
                Some(REDACTED_SAMPLE)
            );
            assert_eq!(
                slot.display_sample(TargetSlot::CustomPlain).as_deref(),
                Some(REDACTED_SAMPLE)
            );
        }

        let passkey_slot = slot_by_name(&source, "passkey");
        assert_eq!(
            passkey_slot.unimportable,
            Some(UnimportableReason::PasskeyMissingPrivateKey { count: 1 })
        );
        assert_eq!(passkey_slot.default_target, TargetSlot::Ignore);
        assert!(passkey_slot.allowed_targets.is_empty());
        assert_eq!(
            passkey_slot.display_sample(TargetSlot::Ignore).as_deref(),
            Some("原文件不含私钥 · 1 条")
        );

        let files_slot = slot_by_name(&source, "files/*");
        assert_eq!(files_slot.default_target, TargetSlot::AttachmentBundle);
        assert_eq!(
            files_slot
                .display_sample(TargetSlot::AttachmentBundle)
                .as_deref(),
            Some("diagram.bin 等 2 个文件")
        );

        let login_rec = &source.records[0];
        assert_eq!(login_rec.template_hint, Some(Template::Login));
        assert_eq!(
            record_value(&source, login_rec, "vault"),
            &RawValue::GroupSegments(vec!["Personal".to_owned()])
        );
        assert_eq!(
            record_value(&source, login_rec, "urls"),
            &RawValue::NamedFields(vec![
                RawNamedField {
                    key: "URL 2".to_owned(),
                    value: Zeroizing::new("https://sso.acme.example.com".to_owned()),
                    protected: false,
                    template_kind: None,
                },
                RawNamedField {
                    key: "URL 3".to_owned(),
                    value: Zeroizing::new("https://api.acme.example.com".to_owned()),
                    protected: false,
                    template_kind: None,
                },
            ])
        );
        assert_eq!(
            record_value(&source, login_rec, "tags"),
            &RawValue::Tags(vec!["work".to_owned(), "cloud".to_owned()])
        );

        let card_rec = &source.records[1];
        assert_eq!(card_rec.template_hint, Some(Template::BankCard));
        assert_eq!(
            record_value(&source, card_rec, "archived"),
            &RawValue::Tags(vec!["已归档".to_owned()])
        );
        let RawValue::NamedFields(card_fields) = record_value(&source, card_rec, "creditCard")
        else {
            panic!("expected NamedFields for creditCard");
        };
        assert!(card_fields.iter().any(|f| {
            f.template_kind == Some(TemplateFieldKind::Cardholder)
                && f.value.as_str() == "Alice Example"
                && !f.protected
        }));
        assert!(card_fields.iter().any(|f| {
            f.template_kind == Some(TemplateFieldKind::CardNumber)
                && f.value.as_str() == "4111000000001111"
                && f.protected
        }));
        assert!(card_fields.iter().any(|f| {
            f.template_kind == Some(TemplateFieldKind::ExpiryDate)
                && f.value.as_str() == "12/2028"
                && !f.protected
        }));
        assert!(card_fields.iter().any(|f| {
            f.template_kind == Some(TemplateFieldKind::SecurityCode)
                && f.value.as_str() == "987"
                && f.protected
        }));
        assert!(card_fields.iter().any(|f| {
            f.template_kind.is_none() && f.key == "PIN" && f.value.as_str() == "4321" && f.protected
        }));

        let id_rec = &source.records[2];
        assert_eq!(id_rec.template_hint, Some(Template::Identity));
        let RawValue::NamedFields(id_fields) = record_value(&source, id_rec, "identity") else {
            panic!("expected NamedFields for identity");
        };
        assert_eq!(
            id_fields[0].template_kind,
            Some(TemplateFieldKind::FullName)
        );
        assert_eq!(id_fields[0].value.as_str(), "Alice Q. Example");
        assert!(id_fields.iter().any(|f| {
            f.template_kind == Some(TemplateFieldKind::BirthDate)
                && f.value.as_str() == "1990-05-20"
        }));
        assert!(id_fields.iter().any(|f| {
            f.template_kind == Some(TemplateFieldKind::IdNumber)
                && f.value.as_str() == "000-00-0000"
                && f.protected
        }));
        assert!(
            id_fields
                .iter()
                .any(|f| f.value.as_str() == "100 Main St, Metropolis, CA, 90210, US")
        );

        let srv_rec = &source.records[3];
        assert_eq!(srv_rec.template_hint, Some(Template::Server));
        assert_eq!(
            record_value(&source, srv_rec, "username"),
            &RawValue::Text(Zeroizing::new("deploy".to_owned()))
        );
        assert_eq!(
            record_value(&source, srv_rec, "password"),
            &RawValue::Text(Zeroizing::new("synthetic-srv-pw".to_owned()))
        );
        let RawValue::NamedFields(srv_fields) = record_value(&source, srv_rec, "server") else {
            panic!("expected NamedFields for server");
        };
        assert!(
            srv_fields
                .iter()
                .any(|f| f.template_kind == Some(TemplateFieldKind::Host)
                    && f.value.as_str() == "10.0.0.42")
        );
        assert!(srv_fields.iter().any(
            |f| f.template_kind == Some(TemplateFieldKind::Port) && f.value.as_str() == "2222"
        ));
        assert!(srv_fields.iter().any(|f| {
            f.template_kind == Some(TemplateFieldKind::PrivateKey)
                && f.protected
                && f.value.contains("BEGIN SYNTHETIC KEY")
        }));
        assert!(
            srv_fields
                .iter()
                .any(|f| f.key == "Public Key"
                    && f.value.as_str() == "ssh-ed25519 AAAAC3NzaSynthetic")
        );

        let doc_rec = &source.records[4];
        assert_eq!(doc_rec.template_hint, Some(Template::SecureNote));
        let RawValue::Attachments(atts) = record_value(&source, doc_rec, "files/*") else {
            panic!("expected Attachments on document item");
        };
        assert_eq!(atts.len(), 2);
        assert_eq!(atts[0].name, "diagram.bin");
        assert_eq!(atts[0].bytes.as_slice(), binary_attachment.as_slice());
        assert_eq!(atts[1].name, "notes.txt");
        assert_eq!(atts[1].bytes.as_slice(), text_attachment);

        let pw_rec = &source.records[5];
        assert_eq!(pw_rec.template_hint, Some(Template::Login));
        assert_eq!(
            record_value(&source, pw_rec, "password"),
            &RawValue::Text(Zeroizing::new("synthetic-standalone-pw".to_owned()))
        );
    }

    #[test]
    fn missing_attachment_bytes_emits_unbundled_attachment_slot() {
        let export_data = serde_json::json!({
            "accounts": [{
                "vaults": [{
                    "attrs": { "name": "Personal" },
                    "items": [{
                        "categoryUuid": "006",
                        "state": "active",
                        "overview": { "title": "Missing Doc" },
                        "details": {
                            "documentAttributes": {
                                "fileName": "ghost.pdf",
                                "documentId": "doc_missing"
                            }
                        }
                    }]
                }]
            }]
        });
        let payload = serde_json::to_vec(&export_data).expect("json");
        let zip = build_zip(&[TestZipEntry::deflated("export.data", &payload)], b"");
        let source = parse_onepassword_1pux(&zip).expect("parses item with unbundled doc");
        let unbundled = slot_by_name(&source, "files");
        assert_eq!(
            unbundled.unimportable,
            Some(UnimportableReason::AttachmentNotBundled { count: 1 })
        );
        assert_eq!(
            unbundled.display_sample(TargetSlot::Ignore).as_deref(),
            Some("原文件未内联内容 · 1 条")
        );
    }

    #[test]
    fn non_1pux_zip_without_export_data_returns_unrecognized_format() {
        let docx_like = build_zip(
            &[
                TestZipEntry::deflated("[Content_Types].xml", b"<Types/>"),
                TestZipEntry::deflated("word/document.xml", b"<w:document/>"),
            ],
            b"",
        );
        assert_eq!(
            parse_onepassword_1pux(&docx_like),
            Err(TransferError::UnrecognizedFormat)
        );

        let empty_zip = build_zip(&[], b"");
        assert_eq!(
            parse_onepassword_1pux(&empty_zip),
            Err(TransferError::UnrecognizedFormat)
        );
    }

    #[test]
    fn encrypted_zip_entry_returns_encrypted_export_unsupported() {
        let mut encrypted_entry = TestZipEntry::stored("export.data", b"encrypted-bytes");
        encrypted_entry.flags = ZIP_FLAG_ENCRYPTED;
        let zip = build_zip(&[encrypted_entry], b"");
        assert_eq!(
            parse_onepassword_1pux(&zip),
            Err(TransferError::EncryptedExportUnsupported)
        );
    }

    #[test]
    fn corrupted_crc32_and_truncated_deflate_return_corrupted() {
        let valid_json = br#"{"accounts":[{"vaults":[{"attrs":{"name":"V"},"items":[{"categoryUuid":"003","overview":{"title":"N"},"details":{"notesPlain":"ok"}}]}]}]}"#;

        let mut bad_crc = TestZipEntry::deflated("export.data", valid_json);
        bad_crc.crc32_override = Some(crc32_ieee(valid_json) ^ 0x0000_0001);
        let bad_crc_zip = build_zip(&[bad_crc], b"");
        assert_eq!(
            parse_onepassword_1pux(&bad_crc_zip),
            Err(TransferError::Corrupted)
        );

        let mut truncated = TestZipEntry::deflated("export.data", valid_json);
        truncated.raw_compressed_override = Some(vec![0x78, 0x9C, 0x01]);
        let truncated_zip = build_zip(&[truncated], b"");
        assert_eq!(
            parse_onepassword_1pux(&truncated_zip),
            Err(TransferError::Corrupted)
        );
    }

    #[test]
    fn unsupported_compression_method_returns_unsupported_version() {
        let mut bzip2_entry = TestZipEntry::stored("export.data", b"{}");
        bzip2_entry.method = 12;
        let zip = build_zip(&[bzip2_entry], b"");
        assert_eq!(
            parse_onepassword_1pux(&zip),
            Err(TransferError::UnsupportedVersion)
        );
    }

    #[test]
    fn only_trashed_items_returns_empty_source() {
        let trashed_only = br#"{"accounts":[{"vaults":[{"attrs":{"name":"V"},"items":[{"categoryUuid":"001","state":"trashed","overview":{"title":"Old"},"details":{}}]}]}]}"#;
        let zip = build_zip(&[TestZipEntry::deflated("export.data", trashed_only)], b"");
        assert_eq!(
            parse_onepassword_1pux(&zip),
            Err(TransferError::EmptySource)
        );
    }

    #[test]
    fn zip_bomb_and_oversized_payloads_enforce_strict_memory_limits() {
        let oversized_data = vec![b' '; MAX_1PUX_DATA_JSON_BYTES + 1024];
        let mut lying_data_bomb = TestZipEntry::deflated("export.data", &oversized_data);
        lying_data_bomb.uncompressed_size_override = Some(64);
        let data_bomb_zip = build_zip(&[lying_data_bomb], b"");
        assert_eq!(
            parse_onepassword_1pux(&data_bomb_zip),
            Err(TransferError::TooLarge)
        );

        let one_item_with_file = serde_json::json!({
            "accounts": [{
                "vaults": [{
                    "attrs": { "name": "V" },
                    "items": [{
                        "categoryUuid": "006",
                        "overview": { "title": "BombAttachment" },
                        "details": {
                            "documentAttributes": {
                                "fileName": "bomb.bin",
                                "documentId": "doc_bomb"
                            }
                        }
                    }]
                }]
            }]
        });
        let item_json = serde_json::to_vec(&one_item_with_file).expect("json");
        let oversized_att = vec![0u8; MAX_1PUX_SINGLE_ATTACHMENT_BYTES + 1024];
        let mut lying_att_bomb = TestZipEntry::deflated("files/doc_bomb__bomb.bin", &oversized_att);
        lying_att_bomb.uncompressed_size_override = Some(u32::MAX - 10);
        let att_bomb_zip = build_zip(
            &[
                TestZipEntry::deflated("export.data", &item_json),
                lying_att_bomb,
            ],
            b"",
        );
        assert_eq!(
            parse_onepassword_1pux(&att_bomb_zip),
            Err(TransferError::ResourceLimit)
        );

        let chunk = vec![0u8; 14 * 1024 * 1024];
        let five_files_json = serde_json::json!({
            "accounts": [{
                "vaults": [{
                    "attrs": { "name": "V" },
                    "items": (0..5).map(|i| serde_json::json!({
                        "categoryUuid": "006",
                        "overview": { "title": format!("Doc {i}") },
                        "details": {
                            "documentAttributes": {
                                "fileName": format!("part{i}.bin"),
                                "documentId": format!("d{i}")
                            }
                        }
                    })).collect::<Vec<_>>()
                }]
            }]
        });
        let five_json_bytes = serde_json::to_vec(&five_files_json).expect("json");
        let cumulative_zip = build_zip(
            &[
                TestZipEntry::deflated("export.data", &five_json_bytes),
                TestZipEntry::deflated("files/d0__part0.bin", &chunk),
                TestZipEntry::deflated("files/d1__part1.bin", &chunk),
                TestZipEntry::deflated("files/d2__part2.bin", &chunk),
                TestZipEntry::deflated("files/d3__part3.bin", &chunk),
                TestZipEntry::deflated("files/d4__part4.bin", &chunk),
            ],
            b"",
        );
        assert_eq!(
            parse_onepassword_1pux(&cumulative_zip),
            Err(TransferError::ResourceLimit)
        );

        let mut zip64_eocd = build_zip(&[TestZipEntry::stored("export.data", b"{}")], b"");
        let eocd_total_entries_offset = zip64_eocd.len() - ZIP_EOCD_MIN_LEN + 10;
        zip64_eocd[eocd_total_entries_offset..eocd_total_entries_offset + 2]
            .copy_from_slice(&ZIP64_U16_SENTINEL.to_le_bytes());
        assert_eq!(
            parse_onepassword_1pux(&zip64_eocd),
            Err(TransferError::ResourceLimit)
        );
    }

    #[test]
    fn round_trips_1pux_through_parse_import_source_and_resolver_into_kdbx() {
        use keepass::Database;

        use crate::transfer::{
            ImportDestination, ImportOptions, apply_resolved_import, build_import_preview,
            default_slot_mappings, parse_import_source,
        };

        let export_data = serde_json::json!({
            "accounts": [{
                "vaults": [{
                    "attrs": { "name": "Ops" },
                    "items": [
                        {
                            "categoryUuid": "001",
                            "state": "archived",
                            "overview": {
                                "title": "Ops Login",
                                "url": "https://ops.example.com",
                                "tags": ["prod"]
                            },
                            "details": {
                                "loginFields": [
                                    { "value": "ops-user", "designation": "username", "fieldType": "T" },
                                    { "value": "synthetic-ops-pw", "designation": "password", "fieldType": "P" }
                                ],
                                "sections": [{
                                    "title": "2FA",
                                    "fields": [{
                                        "title": "TOTP",
                                        "id": "totp",
                                        "value": { "totp": "otpauth://totp/Ops:ops-user?secret=JBSWY3DPEHPK3PXP&issuer=Ops" }
                                    }]
                                }]
                            }
                        },
                        {
                            "categoryUuid": "006",
                            "state": "active",
                            "overview": { "title": "Runbook" },
                            "details": {
                                "notesPlain": "Incident runbook",
                                "documentAttributes": {
                                    "fileName": "runbook.bin",
                                    "documentId": "rb1"
                                }
                            }
                        }
                    ]
                }]
            }]
        });
        let json_bytes = serde_json::to_vec(&export_data).expect("json");
        let bin_payload = [0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x42];
        let archive = build_zip(
            &[
                TestZipEntry::deflated("export.data", &json_bytes),
                TestZipEntry::deflated("files/rb1__runbook.bin", &bin_payload),
            ],
            b"",
        );

        let source =
            parse_import_source(&archive, Some("vault.1pux")).expect("dispatch 1pux by zip magic");
        assert_eq!(source.kind, SourceKind::OnePassword1Pux);

        let mappings = default_slot_mappings(&source.slots);
        let options = ImportOptions {
            csv_has_header: true,
            destination: ImportDestination::ExistingHierarchy,
            skip_exact_duplicates: true,
        };
        let mut db = Database::new();
        let (preview, plan) = build_import_preview(
            "vault.1pux",
            &source,
            &mappings,
            &options,
            "导入 · 2026-12-26",
            &db,
        )
        .expect("build preview");

        assert_eq!(preview.importable_entries, 2);
        assert_eq!(preview.importable_attachments, 1);
        assert!(preview.anomalies.is_empty());

        let summary = apply_resolved_import(&plan, &mut db).expect("apply into kdbx");
        assert_eq!(summary.imported_entries, 2);
        assert_eq!(summary.imported_groups, 1);

        let root = db.root();
        let ops_group = root
            .groups()
            .find(|g| g.name == "Ops")
            .expect("Ops group created");
        assert_eq!(ops_group.entries().count(), 2);
    }
}
