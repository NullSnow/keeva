//! RFC 4180 CSV import adapter with delimiter detection, eight-dialect header mapping,
//! single-value collision resolution, and interactive header-row toggling.
use zeroize::Zeroizing;

use crate::template::Template;

use super::types::{
    CsvPhysicalRow, CsvRawTable, MAX_IMPORT_ENTRIES, MAX_IMPORT_TEXT_BYTES, RawImportSource,
    RawNamedField, RawRecord, RawValue, SlotId, SourceKind, SourceSlot, TargetSlot, TransferError,
};

const MAX_CSV_COLUMNS: usize = 256;
const DELIMITER_PROBE_LINES: usize = 10;
const CANDIDATE_DELIMITERS: [u8; 3] = *b",\t;";

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpecialColumn {
    None,
    BitwardenType,
    BitwardenFields,
    Archived,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeaderMatch {
    Single { target: TargetSlot, tier: u8 },
    Multi(TargetSlot),
    Empty,
    Unknown,
}

struct ClassifiedHeader {
    matched: HeaderMatch,
    special: SpecialColumn,
    source_secret: bool,
    known_keyword: bool,
}

pub fn parse_csv(bytes: &[u8]) -> Result<RawImportSource, TransferError> {
    if bytes.len() > MAX_IMPORT_TEXT_BYTES {
        return Err(TransferError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| TransferError::NotUtf8)?;
    let body = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if body.trim().is_empty() {
        return Err(TransferError::EmptySource);
    }

    let delimiter = detect_delimiter(body);
    let mut rows = lex_non_blank_rows(body, delimiter)?;
    if rows.is_empty() {
        return Err(TransferError::EmptySource);
    }

    let column_count = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
    if column_count == 0 {
        return Err(TransferError::EmptySource);
    }
    if column_count > MAX_CSV_COLUMNS {
        return Err(TransferError::ResourceLimit);
    }
    if column_count == 1 && is_unrecognized_single_column_doc(&rows) {
        return Err(TransferError::UnrecognizedFormat);
    }

    for row in &mut rows {
        if row.cells.len() < column_count {
            row.cells
                .resize_with(column_count, || Zeroizing::new(String::new()));
        }
    }

    let detected_has_header = detect_has_header(&rows);
    if detected_has_header && rows.len() < 2 {
        return Err(TransferError::EmptySource);
    }

    let table = CsvRawTable {
        delimiter,
        column_count,
        detected_has_header,
        rows,
    };
    rebuild_csv_with_header(&table, detected_has_header)
}

pub fn rebuild_csv_with_header(
    table: &CsvRawTable,
    has_header: bool,
) -> Result<RawImportSource, TransferError> {
    if table.rows.is_empty() || table.column_count == 0 {
        return Err(TransferError::EmptySource);
    }
    if table.column_count > MAX_CSV_COLUMNS {
        return Err(TransferError::ResourceLimit);
    }

    let data_rows = if has_header {
        table.rows.get(1..).unwrap_or(&[])
    } else {
        &table.rows[..]
    };
    if data_rows.len() > MAX_IMPORT_ENTRIES {
        return Err(TransferError::TooManyItems);
    }

    let samples: Vec<Option<Zeroizing<String>>> = (0..table.column_count)
        .map(|col_idx| {
            data_rows.iter().find_map(|row| {
                let cell = row.cells.get(col_idx)?;
                (!cell.trim().is_empty()).then(|| cell.clone())
            })
        })
        .collect();

    let (slots, specials) = if has_header {
        build_header_slots(&table.rows[0], table.column_count, &samples)
    } else {
        let slots = build_headerless_slots(table.column_count, &samples);
        (slots, vec![SpecialColumn::None; table.column_count])
    };

    let records = build_records(data_rows, table.column_count, &specials);

    Ok(RawImportSource {
        kind: SourceKind::Csv {
            delimiter: table.delimiter,
            has_header,
        },
        slots,
        records,
        csv_table: Some(table.clone()),
    })
}

fn detect_delimiter(text: &str) -> u8 {
    let bytes = text.as_bytes();
    let mut samples: Vec<[usize; 3]> = Vec::with_capacity(DELIMITER_PROBE_LINES);
    let mut counts = [0usize; 3];
    let mut has_payload = false;
    let mut in_quotes = false;
    let mut pos = 0usize;

    while pos < bytes.len() && samples.len() < DELIMITER_PROBE_LINES {
        let b = bytes[pos];
        if in_quotes {
            if b == b'"' {
                if pos + 1 < bytes.len() && bytes[pos + 1] == b'"' {
                    has_payload = true;
                    pos += 2;
                    continue;
                }
                in_quotes = false;
            } else if !matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                has_payload = true;
            }
            pos += 1;
            continue;
        }

        match b {
            b'"' => {
                in_quotes = true;
                pos += 1;
            }
            b',' => {
                counts[0] += 1;
                pos += 1;
            }
            b'\t' => {
                counts[1] += 1;
                pos += 1;
            }
            b';' => {
                counts[2] += 1;
                pos += 1;
            }
            b'\r' | b'\n' => {
                if b == b'\r' && pos + 1 < bytes.len() && bytes[pos + 1] == b'\n' {
                    pos += 2;
                } else {
                    pos += 1;
                }
                if has_payload {
                    samples.push([counts[0] + 1, counts[1] + 1, counts[2] + 1]);
                }
                counts = [0; 3];
                has_payload = false;
            }
            b' ' => {
                pos += 1;
            }
            _ => {
                has_payload = true;
                pos += 1;
            }
        }
    }

    if samples.len() < DELIMITER_PROBE_LINES
        && ((!in_quotes && has_payload)
            || (samples.is_empty() && (counts[0] > 0 || counts[1] > 0 || counts[2] > 0)))
    {
        samples.push([counts[0] + 1, counts[1] + 1, counts[2] + 1]);
    }

    if samples.is_empty() {
        return b',';
    }

    let mut best_delim = b',';
    let mut best_cols = 1usize;
    for (idx, delim) in CANDIDATE_DELIMITERS.into_iter().enumerate() {
        let first_cols = samples[0][idx];
        if first_cols > 1
            && samples.iter().all(|row| row[idx] == first_cols)
            && first_cols > best_cols
        {
            best_cols = first_cols;
            best_delim = delim;
        }
    }
    if best_cols > 1 {
        return best_delim;
    }

    let mut best_ragged: Option<(usize, usize, usize, u8)> = None;
    for (idx, delim) in CANDIDATE_DELIMITERS.into_iter().enumerate() {
        let first_cols = samples[0][idx];
        if first_cols <= 1 {
            continue;
        }
        let active_rows = samples.iter().filter(|row| row[idx] > 1).count();
        if samples.len() > 1 && active_rows * 2 < samples.len() {
            continue;
        }
        let drift: usize = samples
            .iter()
            .map(|row| row[idx].abs_diff(first_cols))
            .sum();
        let score = (active_rows, first_cols, usize::MAX - drift);
        if best_ragged
            .is_none_or(|(b_act, b_cols, b_inv_drift, _)| score > (b_act, b_cols, b_inv_drift))
        {
            best_ragged = Some((score.0, score.1, score.2, delim));
        }
    }
    if let Some((_, _, _, delim)) = best_ragged {
        return delim;
    }
    best_delim
}

const fn is_non_delim_hspace(byte: u8, delim: u8) -> bool {
    byte != delim && (byte == b' ' || byte == b'\t')
}

struct CsvLexer<'a> {
    text: &'a str,
    bytes: &'a [u8],
    delim: u8,
    pos: usize,
    line: usize,
}

impl<'a> CsvLexer<'a> {
    const fn new(text: &'a str, delim: u8) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            delim,
            pos: 0,
            line: 1,
        }
    }

    fn next_row(&mut self) -> Result<Option<CsvPhysicalRow>, TransferError> {
        if self.pos >= self.bytes.len() {
            return Ok(None);
        }

        let line_number = self.line;
        let mut cells = Vec::new();

        loop {
            if cells.len() >= MAX_CSV_COLUMNS {
                return Err(TransferError::ResourceLimit);
            }
            let cell = self.next_cell()?;
            cells.push(cell);

            if self.pos >= self.bytes.len() {
                return Ok(Some(CsvPhysicalRow { line_number, cells }));
            }

            let next = self.bytes[self.pos];
            if next == self.delim {
                self.pos += 1;
                continue;
            }
            if next == b'\r' {
                self.pos += 1;
                if self.pos < self.bytes.len() && self.bytes[self.pos] == b'\n' {
                    self.pos += 1;
                }
                self.line += 1;
                return Ok(Some(CsvPhysicalRow { line_number, cells }));
            }
            if next == b'\n' {
                self.pos += 1;
                self.line += 1;
                return Ok(Some(CsvPhysicalRow { line_number, cells }));
            }
            return Err(TransferError::Corrupted);
        }
    }

    fn next_cell(&mut self) -> Result<Zeroizing<String>, TransferError> {
        let mut lookahead = self.pos;
        while lookahead < self.bytes.len() && is_non_delim_hspace(self.bytes[lookahead], self.delim)
        {
            lookahead += 1;
        }

        if lookahead < self.bytes.len() && self.bytes[lookahead] == b'"' {
            self.pos = lookahead + 1;
            return self.read_quoted_cell();
        }

        self.read_unquoted_cell()
    }

    fn read_quoted_cell(&mut self) -> Result<Zeroizing<String>, TransferError> {
        let mut buf = Zeroizing::new(String::new());
        let mut seg_start = self.pos;

        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'"' => {
                    buf.push_str(&self.text[seg_start..self.pos]);
                    self.pos += 1;
                    if self.pos < self.bytes.len() && self.bytes[self.pos] == b'"' {
                        buf.push('"');
                        self.pos += 1;
                        seg_start = self.pos;
                        continue;
                    }
                    while self.pos < self.bytes.len()
                        && is_non_delim_hspace(self.bytes[self.pos], self.delim)
                    {
                        self.pos += 1;
                    }
                    if self.pos < self.bytes.len() {
                        let after = self.bytes[self.pos];
                        if after != self.delim && after != b'\r' && after != b'\n' {
                            return Err(TransferError::Corrupted);
                        }
                    }
                    return Ok(buf);
                }
                b'\r' => {
                    self.pos += 1;
                    if self.pos < self.bytes.len() && self.bytes[self.pos] == b'\n' {
                        self.pos += 1;
                    }
                    self.line += 1;
                }
                b'\n' => {
                    self.pos += 1;
                    self.line += 1;
                }
                _ => {
                    self.pos += 1;
                }
            }
        }

        Err(TransferError::Corrupted)
    }

    fn read_unquoted_cell(&mut self) -> Result<Zeroizing<String>, TransferError> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == self.delim || b == b'\r' || b == b'\n' {
                break;
            }
            if b == b'"' {
                return Err(TransferError::Corrupted);
            }
            self.pos += 1;
        }

        Ok(Zeroizing::new(self.text[start..self.pos].to_owned()))
    }
}

fn is_unrecognized_single_column_doc(rows: &[CsvPhysicalRow]) -> bool {
    let Some(first) = rows.first().and_then(|r| r.cells.first()) else {
        return false;
    };
    if classify_header(first).known_keyword {
        return false;
    }
    let kv_lines = rows
        .iter()
        .take(5)
        .filter(|row| {
            let line = row.cells.first().map_or("", |c| c.trim());
            line.split_once(':').is_some_and(|(key, rest)| {
                !key.is_empty()
                    && !rest.starts_with("//")
                    && (rest.is_empty() || rest.starts_with(' '))
                    && key
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
            })
        })
        .count();
    kv_lines >= 2 || (rows.len() == 1 && kv_lines == 1)
}

fn lex_non_blank_rows(text: &str, delim: u8) -> Result<Vec<CsvPhysicalRow>, TransferError> {
    let mut lexer = CsvLexer::new(text, delim);
    let mut rows = Vec::new();
    while let Some(row) = lexer.next_row()? {
        if row.cells.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        if rows.len() > MAX_IMPORT_ENTRIES {
            return Err(TransferError::TooManyItems);
        }
        rows.push(row);
    }
    Ok(rows)
}

fn normalize_header(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(['_', '-']);
    let mut normalized = String::with_capacity(trimmed.len());
    let mut prev_sep = false;
    for ch in trimmed.chars() {
        if matches!(ch, ' ' | '\t' | '_' | '-') {
            if !normalized.is_empty() {
                prev_sep = true;
            }
        } else {
            if prev_sep {
                normalized.push(' ');
                prev_sep = false;
            }
            normalized.push(ch.to_ascii_lowercase());
        }
    }
    normalized
}

fn classify_header(raw: &str) -> ClassifiedHeader {
    if raw.trim().is_empty() {
        return ClassifiedHeader {
            matched: HeaderMatch::Empty,
            special: SpecialColumn::None,
            source_secret: false,
            known_keyword: false,
        };
    }

    let norm = normalize_header(raw);
    let s = norm.as_str();

    if s == "type" {
        return ClassifiedHeader {
            matched: HeaderMatch::Multi(TargetSlot::Ignore),
            special: SpecialColumn::BitwardenType,
            source_secret: false,
            known_keyword: true,
        };
    }
    if s == "fields" {
        return ClassifiedHeader {
            matched: HeaderMatch::Multi(TargetSlot::CustomPlain),
            special: SpecialColumn::BitwardenFields,
            source_secret: false,
            known_keyword: true,
        };
    }
    if s == "archived" {
        return ClassifiedHeader {
            matched: HeaderMatch::Multi(TargetSlot::Tags),
            special: SpecialColumn::Archived,
            source_secret: false,
            known_keyword: true,
        };
    }

    let matched = match s {
        "title" | "标题" => Some(HeaderMatch::Single {
            target: TargetSlot::Title,
            tier: 1,
        }),
        "name" | "名称" | "网站名称" => Some(HeaderMatch::Single {
            target: TargetSlot::Title,
            tier: 2,
        }),
        "account" | "service" | "item" | "项目" => Some(HeaderMatch::Single {
            target: TargetSlot::Title,
            tier: 3,
        }),

        "username" | "user name" | "login username" | "用户名" => Some(HeaderMatch::Single {
            target: TargetSlot::Username,
            tier: 1,
        }),
        "user" | "login" | "login name" | "userid" | "user id" | "账号" | "账户" | "登录名" => {
            Some(HeaderMatch::Single {
                target: TargetSlot::Username,
                tier: 2,
            })
        }
        "email" | "邮箱" => Some(HeaderMatch::Single {
            target: TargetSlot::Username,
            tier: 3,
        }),

        "password" | "login password" | "密码" => Some(HeaderMatch::Single {
            target: TargetSlot::Password,
            tier: 1,
        }),
        "pass" | "passwd" | "口令" => Some(HeaderMatch::Single {
            target: TargetSlot::Password,
            tier: 2,
        }),
        "secret" => Some(HeaderMatch::Single {
            target: TargetSlot::Password,
            tier: 3,
        }),

        "url" | "login uri" | "网址" => Some(HeaderMatch::Single {
            target: TargetSlot::Url,
            tier: 1,
        }),
        "uri" | "website" | "web site" | "homepage" | "链接" | "网站" => {
            Some(HeaderMatch::Single {
                target: TargetSlot::Url,
                tier: 2,
            })
        }
        "host url" | "origin" | "地址" => Some(HeaderMatch::Single {
            target: TargetSlot::Url,
            tier: 3,
        }),

        "totp" | "login totp" | "otpauth" | "otp auth" | "totp secret key" | "二次验证码" => {
            Some(HeaderMatch::Single {
                target: TargetSlot::Totp,
                tier: 1,
            })
        }
        "otp" | "two factor" | "2fa" | "mfa" | "验证码" | "动态口令" => {
            Some(HeaderMatch::Single {
                target: TargetSlot::Totp,
                tier: 2,
            })
        }

        "group" | "folder" | "分组" | "文件夹" => Some(HeaderMatch::Single {
            target: TargetSlot::GroupPath,
            tier: 1,
        }),
        "vault" | "path" | "目录" => Some(HeaderMatch::Single {
            target: TargetSlot::GroupPath,
            tier: 2,
        }),
        "category" | "分类" => Some(HeaderMatch::Single {
            target: TargetSlot::GroupPath,
            tier: 3,
        }),

        "notes" | "note" | "comments" | "comment" | "memo" | "description" | "extra" | "备注"
        | "说明" | "注释" => Some(HeaderMatch::Multi(TargetSlot::Notes)),

        "tags" | "tag" | "labels" | "关键词" | "标签" => {
            Some(HeaderMatch::Multi(TargetSlot::Tags))
        }

        "httprealm"
        | "http realm"
        | "formactionorigin"
        | "form action origin"
        | "guid"
        | "uuid"
        | "id"
        | "timecreated"
        | "time created"
        | "timelastused"
        | "time last used"
        | "timepasswordchanged"
        | "time password changed"
        | "created"
        | "modified"
        | "last modified"
        | "lastmodified"
        | "favorite"
        | "favourite"
        | "reprompt" => Some(HeaderMatch::Multi(TargetSlot::Ignore)),

        _ => None,
    };

    let is_password_or_totp = matches!(
        matched,
        Some(HeaderMatch::Single {
            target: TargetSlot::Password | TargetSlot::Totp,
            ..
        })
    );
    let is_extra_secret = matches!(
        s,
        "pin"
            | "cvv"
            | "cvc"
            | "security code"
            | "securitycode"
            | "private key"
            | "privatekey"
            | "secret key"
            | "secretkey"
            | "安全码"
            | "私钥"
    );

    ClassifiedHeader {
        matched: matched.unwrap_or(HeaderMatch::Unknown),
        special: SpecialColumn::None,
        source_secret: is_password_or_totp || is_extra_secret,
        known_keyword: matched.is_some(),
    }
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn is_url_value(value: &str) -> bool {
    let trimmed = value.trim();
    starts_with_ignore_ascii_case(trimmed, "http://")
        || starts_with_ignore_ascii_case(trimmed, "https://")
}

fn is_otpauth_value(value: &str) -> bool {
    starts_with_ignore_ascii_case(value.trim(), "otpauth://")
}

fn looks_like_email(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '/' | ':'))
    {
        return false;
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.contains('@') {
        return false;
    }
    let Some((host, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    !host.is_empty() && !tld.is_empty()
}

fn looks_like_data_cell(value: &str) -> bool {
    is_url_value(value) || is_otpauth_value(value) || looks_like_email(value)
}

fn detect_has_header(rows: &[CsvPhysicalRow]) -> bool {
    let Some(first_row) = rows.first() else {
        return false;
    };
    if first_row
        .cells
        .iter()
        .any(|cell| classify_header(cell).known_keyword)
    {
        return true;
    }
    rows.len() >= 2
        && !first_row
            .cells
            .iter()
            .any(|cell| looks_like_data_cell(cell))
}

fn build_header_slots(
    header_row: &CsvPhysicalRow,
    column_count: usize,
    samples: &[Option<Zeroizing<String>>],
) -> (Vec<SourceSlot>, Vec<SpecialColumn>) {
    const SINGLE_TARGETS: [TargetSlot; 6] = [
        TargetSlot::Title,
        TargetSlot::Username,
        TargetSlot::Password,
        TargetSlot::Url,
        TargetSlot::Totp,
        TargetSlot::GroupPath,
    ];

    let classified: Vec<ClassifiedHeader> = (0..column_count)
        .map(|col_idx| {
            let raw = header_row.cells.get(col_idx).map_or("", |c| c.as_str());
            classify_header(raw)
        })
        .collect();

    let mut winners = [None::<usize>; SINGLE_TARGETS.len()];
    for (target_idx, single_target) in SINGLE_TARGETS.into_iter().enumerate() {
        let mut best: Option<(u8, usize)> = None;
        for (col_idx, info) in classified.iter().enumerate() {
            if let HeaderMatch::Single { target, tier } = info.matched
                && target == single_target
            {
                let candidate = (tier, col_idx);
                if best.is_none_or(|prev| candidate < prev) {
                    best = Some(candidate);
                }
            }
        }
        winners[target_idx] = best.map(|(_, col_idx)| col_idx);
    }

    let mut slots = Vec::with_capacity(column_count);
    let mut specials = Vec::with_capacity(column_count);

    for (col_idx, info) in classified.into_iter().enumerate() {
        let raw_header = header_row.cells.get(col_idx).map_or("", |cell| cell.trim());
        let source_name = if raw_header.is_empty() {
            format!("第 {} 列", col_idx + 1)
        } else {
            raw_header.to_owned()
        };

        let raw_sample = samples.get(col_idx).cloned().flatten();
        let default_target = match info.matched {
            HeaderMatch::Single { target, .. } => {
                let is_winner = SINGLE_TARGETS
                    .iter()
                    .position(|t| *t == target)
                    .is_some_and(|idx| winners[idx] == Some(col_idx));
                if is_winner {
                    target
                } else {
                    TargetSlot::CustomPlain
                }
            }
            HeaderMatch::Multi(target) => target,
            HeaderMatch::Empty => {
                if raw_sample.is_some() {
                    TargetSlot::CustomPlain
                } else {
                    TargetSlot::Ignore
                }
            }
            HeaderMatch::Unknown => TargetSlot::CustomPlain,
        };

        slots.push(SourceSlot {
            id: SlotId(col_idx as u16),
            source_name,
            column_index: Some(col_idx + 1),
            raw_sample,
            source_secret: info.source_secret,
            default_target,
            allowed_targets: TargetSlot::SCALAR_TARGETS.to_vec(),
            unimportable: None,
        });
        specials.push(info.special);
    }

    (slots, specials)
}

fn build_headerless_slots(
    column_count: usize,
    samples: &[Option<Zeroizing<String>>],
) -> Vec<SourceSlot> {
    let mut targets: Vec<Option<(TargetSlot, bool)>> = vec![None; column_count];
    let mut claimed_totp = false;
    let mut claimed_url = false;

    for (col_idx, slot_target) in targets.iter_mut().enumerate() {
        let Some(sample) = samples.get(col_idx).and_then(Option::as_ref) else {
            continue;
        };
        if !claimed_totp && is_otpauth_value(sample) {
            *slot_target = Some((TargetSlot::Totp, true));
            claimed_totp = true;
        } else if !claimed_url && is_url_value(sample) {
            *slot_target = Some((TargetSlot::Url, false));
            claimed_url = true;
        }
    }

    const POSITIONAL_TARGETS: [(TargetSlot, bool); 4] = [
        (TargetSlot::Title, false),
        (TargetSlot::Username, false),
        (TargetSlot::Password, true),
        (TargetSlot::Notes, false),
    ];
    let mut pos_idx = 0usize;
    for (col_idx, slot_target) in targets.iter_mut().enumerate() {
        if slot_target.is_none() {
            let (target, secret) = POSITIONAL_TARGETS
                .get(pos_idx)
                .copied()
                .unwrap_or((TargetSlot::CustomPlain, false));
            let sample_is_otpauth = samples
                .get(col_idx)
                .and_then(Option::as_ref)
                .is_some_and(|sample| is_otpauth_value(sample));
            *slot_target = Some((target, secret || sample_is_otpauth));
            pos_idx += 1;
        }
    }

    targets
        .into_iter()
        .enumerate()
        .map(|(col_idx, assigned)| {
            let (default_target, source_secret) =
                assigned.unwrap_or((TargetSlot::CustomPlain, false));
            SourceSlot {
                id: SlotId(col_idx as u16),
                source_name: format!("第 {} 列", col_idx + 1),
                column_index: Some(col_idx + 1),
                raw_sample: samples.get(col_idx).cloned().flatten(),
                source_secret,
                default_target,
                allowed_targets: TargetSlot::SCALAR_TARGETS.to_vec(),
                unimportable: None,
            }
        })
        .collect()
}

fn build_records(
    data_rows: &[CsvPhysicalRow],
    column_count: usize,
    specials: &[SpecialColumn],
) -> Vec<RawRecord> {
    let mut records = Vec::with_capacity(data_rows.len());

    for row in data_rows {
        let mut template_hint = None;
        let mut values = Vec::new();

        for col_idx in 0..column_count {
            let Some(cell) = row.cells.get(col_idx) else {
                continue;
            };
            let slot_id = SlotId(col_idx as u16);
            let special = specials
                .get(col_idx)
                .copied()
                .unwrap_or(SpecialColumn::None);

            match special {
                SpecialColumn::BitwardenType => {
                    let trimmed = cell.trim();
                    if template_hint.is_none() {
                        if trimmed.eq_ignore_ascii_case("note") {
                            template_hint = Some(Template::SecureNote);
                        } else if trimmed.eq_ignore_ascii_case("login") || trimmed == "1" {
                            template_hint = Some(Template::Login);
                        }
                    }
                    if !cell.is_empty() {
                        values.push((slot_id, RawValue::Text(cell.clone())));
                    }
                }
                SpecialColumn::BitwardenFields => {
                    if cell.trim().is_empty() {
                        continue;
                    }
                    if let Some(named_fields) = parse_bitwarden_fields_cell(cell) {
                        values.push((slot_id, RawValue::NamedFields(named_fields)));
                    } else {
                        values.push((slot_id, RawValue::Text(cell.clone())));
                    }
                }
                SpecialColumn::Archived => {
                    if is_truthy_archived(cell) {
                        values.push((slot_id, RawValue::Tags(vec!["已归档".to_owned()])));
                    }
                }
                SpecialColumn::None => {
                    if !cell.is_empty() {
                        values.push((slot_id, RawValue::Text(cell.clone())));
                    }
                }
            }
        }

        records.push(RawRecord {
            record_label: format!("第 {} 行", row.line_number),
            template_hint,
            values,
        });
    }

    records
}

fn parse_bitwarden_fields_cell(cell: &str) -> Option<Vec<RawNamedField>> {
    let mut fields = Vec::new();
    for line in cell.split(['\r', '\n']) {
        if line.trim().is_empty() {
            continue;
        }
        let (raw_key, raw_value) = line.split_once(':')?;
        let key = raw_key.trim();
        if key.is_empty() {
            return None;
        }
        fields.push(RawNamedField {
            key: key.to_owned(),
            value: Zeroizing::new(raw_value.trim().to_owned()),
            protected: false,
            template_kind: None,
        });
    }
    (!fields.is_empty()).then_some(fields)
}

fn is_truthy_archived(cell: &str) -> bool {
    let trimmed = cell.trim();
    trimmed == "1"
        || trimmed == "已归档"
        || trimmed.eq_ignore_ascii_case("true")
        || trimmed.eq_ignore_ascii_case("yes")
        || trimmed.eq_ignore_ascii_case("y")
        || trimmed.eq_ignore_ascii_case("archived")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::types::REDACTED_SAMPLE;

    fn targets_by_name(source: &RawImportSource) -> Vec<(&str, TargetSlot)> {
        source
            .slots
            .iter()
            .map(|slot| (slot.source_name.as_str(), slot.default_target))
            .collect()
    }

    #[test]
    fn maps_chrome_safari_edge_and_firefox_dialects() {
        let chrome = "name,url,username,password,note\nShop,https://shop.example.invalid,buyer,synthetic-pw-1,delivery memo\n";
        let parsed_chrome = parse_csv(chrome.as_bytes()).expect("parse chrome csv");
        assert_eq!(
            parsed_chrome.kind,
            SourceKind::Csv {
                delimiter: b',',
                has_header: true
            }
        );
        assert_eq!(
            targets_by_name(&parsed_chrome),
            vec![
                ("name", TargetSlot::Title),
                ("url", TargetSlot::Url),
                ("username", TargetSlot::Username),
                ("password", TargetSlot::Password),
                ("note", TargetSlot::Notes),
            ]
        );
        assert_eq!(parsed_chrome.records.len(), 1);
        assert_eq!(parsed_chrome.records[0].record_label, "第 2 行");

        let safari = "Title,URL,Username,Password,Notes,OTPAuth\nMail,https://mail.example.invalid,alice,synthetic-pw-2,icloud note,otpauth://totp/Mail?secret=JBSWY3DPEHPK3PXP\n";
        let parsed_safari = parse_csv(safari.as_bytes()).expect("parse safari csv");
        assert_eq!(
            targets_by_name(&parsed_safari),
            vec![
                ("Title", TargetSlot::Title),
                ("URL", TargetSlot::Url),
                ("Username", TargetSlot::Username),
                ("Password", TargetSlot::Password),
                ("Notes", TargetSlot::Notes),
                ("OTPAuth", TargetSlot::Totp),
            ]
        );
        assert!(parsed_safari.slots[5].source_secret);
        assert_eq!(
            parsed_safari.slots[5].display_sample(TargetSlot::CustomPlain),
            Some(REDACTED_SAMPLE.to_owned())
        );

        let edge = "Title,Url,Username,Password,Note\nPortal,https://edge.example.invalid,bob,synthetic-pw-3,work\n";
        let parsed_edge = parse_csv(edge.as_bytes()).expect("parse edge csv");
        assert_eq!(
            targets_by_name(&parsed_edge),
            vec![
                ("Title", TargetSlot::Title),
                ("Url", TargetSlot::Url),
                ("Username", TargetSlot::Username),
                ("Password", TargetSlot::Password),
                ("Note", TargetSlot::Notes),
            ]
        );

        let firefox = concat!(
            "url,username,password,httpRealm,formActionOrigin,guid,timeCreated,timeLastUsed,timePasswordChanged\n",
            "https://ff.example.invalid,fox,synthetic-pw-4,,https://ff.example.invalid,{0000-1111},1700000000,1700000100,1700000050\n"
        );
        let parsed_firefox = parse_csv(firefox.as_bytes()).expect("parse firefox csv");
        assert_eq!(
            targets_by_name(&parsed_firefox),
            vec![
                ("url", TargetSlot::Url),
                ("username", TargetSlot::Username),
                ("password", TargetSlot::Password),
                ("httpRealm", TargetSlot::Ignore),
                ("formActionOrigin", TargetSlot::Ignore),
                ("guid", TargetSlot::Ignore),
                ("timeCreated", TargetSlot::Ignore),
                ("timeLastUsed", TargetSlot::Ignore),
                ("timePasswordChanged", TargetSlot::Ignore),
            ]
        );
        assert_eq!(
            parsed_firefox.slots[5].display_sample(TargetSlot::Ignore),
            None
        );
        assert_eq!(
            parsed_firefox.slots[5].display_sample(TargetSlot::CustomPlain),
            Some("{0000-1111}".to_owned())
        );
    }

    #[test]
    fn maps_bitwarden_onepassword_keepassxc_enpass_and_chinese_headers() {
        let bitwarden = concat!(
            "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n",
            "Finance/Bank,1,login,Main Bank,memo,\"PIN: 0000\nBranch: Central\",0,https://bank.example.invalid,alice,synthetic-pw-bw,JBSWY3DPEHPK3PXP\n",
            ",0,note,Vault Memo,offline text,plain text without colon,0,,,,\n",
        );
        let parsed_bw = parse_csv(bitwarden.as_bytes()).expect("parse bitwarden csv");
        assert_eq!(
            targets_by_name(&parsed_bw),
            vec![
                ("folder", TargetSlot::GroupPath),
                ("favorite", TargetSlot::Ignore),
                ("type", TargetSlot::Ignore),
                ("name", TargetSlot::Title),
                ("notes", TargetSlot::Notes),
                ("fields", TargetSlot::CustomPlain),
                ("reprompt", TargetSlot::Ignore),
                ("login_uri", TargetSlot::Url),
                ("login_username", TargetSlot::Username),
                ("login_password", TargetSlot::Password),
                ("login_totp", TargetSlot::Totp),
            ]
        );
        assert_eq!(parsed_bw.records[0].template_hint, Some(Template::Login));
        assert_eq!(
            parsed_bw.records[1].template_hint,
            Some(Template::SecureNote)
        );
        let fields_slot = SlotId(5);
        let row0_fields = parsed_bw.records[0]
            .values
            .iter()
            .find(|(id, _)| *id == fields_slot)
            .map(|(_, v)| v);
        assert_eq!(
            row0_fields,
            Some(&RawValue::NamedFields(vec![
                RawNamedField {
                    key: "PIN".to_owned(),
                    value: Zeroizing::new("0000".to_owned()),
                    protected: false,
                    template_kind: None,
                },
                RawNamedField {
                    key: "Branch".to_owned(),
                    value: Zeroizing::new("Central".to_owned()),
                    protected: false,
                    template_kind: None,
                },
            ]))
        );
        let row1_fields = parsed_bw.records[1]
            .values
            .iter()
            .find(|(id, _)| *id == fields_slot)
            .map(|(_, v)| v);
        assert_eq!(
            row1_fields,
            Some(&RawValue::Text(Zeroizing::new(
                "plain text without colon".to_owned()
            )))
        );

        let onepassword = concat!(
            "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\n",
            "Active App,https://active.example.invalid,u1,synthetic-pw-1p1,,false,0,work,note1\n",
            "Old App,https://old.example.invalid,u2,synthetic-pw-1p2,,true,yes,legacy,note2\n",
        );
        let parsed_1p = parse_csv(onepassword.as_bytes()).expect("parse 1password csv");
        assert_eq!(parsed_1p.slots[6].default_target, TargetSlot::Tags);
        let archived_slot = SlotId(6);
        assert!(
            parsed_1p.records[0]
                .values
                .iter()
                .all(|(id, _)| *id != archived_slot),
            "falsy archived cell must not emit a '0' tag"
        );
        assert_eq!(
            parsed_1p.records[1]
                .values
                .iter()
                .find(|(id, _)| *id == archived_slot)
                .map(|(_, v)| v),
            Some(&RawValue::Tags(vec!["已归档".to_owned()]))
        );

        let keepassxc = concat!(
            "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Last Modified\",\"Created\"\r\n",
            "\"Work/Infra\",\"Bastion\",\"ops\",\"synthetic-pw-kp\",\"https://bastion.example.invalid\",\"ssh\",\"JBSWY3DPEHPK3PXP\",\"2026-01-02\",\"2026-01-01\"\r\n",
        );
        let parsed_kp = parse_csv(keepassxc.as_bytes()).expect("parse keepassxc csv");
        assert_eq!(
            targets_by_name(&parsed_kp),
            vec![
                ("Group", TargetSlot::GroupPath),
                ("Title", TargetSlot::Title),
                ("Username", TargetSlot::Username),
                ("Password", TargetSlot::Password),
                ("URL", TargetSlot::Url),
                ("Notes", TargetSlot::Notes),
                ("TOTP", TargetSlot::Totp),
                ("Last Modified", TargetSlot::Ignore),
                ("Created", TargetSlot::Ignore),
            ]
        );

        let enpass = concat!(
            "\"Title\",\"Email\",\"Username\",\"Password\",\"Website\",\"TOTP Secret Key\",\"Notes\",\"Archived\"\n",
            "\"Console\",\"ops@example.invalid\",\"ops_handle\",\"synthetic-pw-en\",\"https://enpass.example.invalid\",\"JBSWY3DPEHPK3PXP\",\"memo\",\"1\"\n",
        );
        let parsed_enpass = parse_csv(enpass.as_bytes()).expect("parse enpass csv");
        assert_eq!(
            targets_by_name(&parsed_enpass),
            vec![
                ("Title", TargetSlot::Title),
                ("Email", TargetSlot::CustomPlain),
                ("Username", TargetSlot::Username),
                ("Password", TargetSlot::Password),
                ("Website", TargetSlot::Url),
                ("TOTP Secret Key", TargetSlot::Totp),
                ("Notes", TargetSlot::Notes),
                ("Archived", TargetSlot::Tags),
            ]
        );
        assert!(parsed_enpass.slots[5].source_secret);

        let zh = "分组,标题,用户名,密码,网址,二次验证码,标签,备注,安全码\n办公,内部系统,zhangsan,synthetic-pw-zh,https://zh.example.invalid,JBSWY3DPEHPK3PXP,核心,说明文本,9527\n";
        let parsed_zh = parse_csv(zh.as_bytes()).expect("parse chinese csv");
        assert_eq!(
            targets_by_name(&parsed_zh),
            vec![
                ("分组", TargetSlot::GroupPath),
                ("标题", TargetSlot::Title),
                ("用户名", TargetSlot::Username),
                ("密码", TargetSlot::Password),
                ("网址", TargetSlot::Url),
                ("二次验证码", TargetSlot::Totp),
                ("标签", TargetSlot::Tags),
                ("备注", TargetSlot::Notes),
                ("安全码", TargetSlot::CustomPlain),
            ]
        );
        assert!(parsed_zh.slots[8].source_secret);
        assert_eq!(
            parsed_zh.slots[8].display_sample(TargetSlot::CustomPlain),
            Some(REDACTED_SAMPLE.to_owned())
        );
    }

    #[test]
    fn detects_semicolon_and_tab_delimiters_bom_multiline_quotes_and_errors() {
        let semi = "\u{FEFF}title;username;password;notes\r\n\"Acme, Inc.\";alice;synthetic-pw-s1;\"line 1\r\nline 2; still quoted\"\r\n\"Quote \"\"Test\"\"\";bob;synthetic-pw-s2;plain\r\n";
        let parsed_semi = parse_csv(semi.as_bytes()).expect("parse semicolon csv");
        assert_eq!(
            parsed_semi.kind,
            SourceKind::Csv {
                delimiter: b';',
                has_header: true
            }
        );
        assert_eq!(parsed_semi.records.len(), 2);
        assert_eq!(
            parsed_semi.records[0].values[0],
            (
                SlotId(0),
                RawValue::Text(Zeroizing::new("Acme, Inc.".to_owned()))
            )
        );
        assert_eq!(
            parsed_semi.records[0].values[3],
            (
                SlotId(3),
                RawValue::Text(Zeroizing::new("line 1\r\nline 2; still quoted".to_owned()))
            )
        );
        assert_eq!(
            parsed_semi.records[1].values[0],
            (
                SlotId(0),
                RawValue::Text(Zeroizing::new("Quote \"Test\"".to_owned()))
            )
        );

        let tsv = "title\tusername\tpassword\rAlpha\tuser1\tsynthetic-pw-t1\rBeta\tuser2\tsynthetic-pw-t2\r";
        let parsed_tsv = parse_csv(tsv.as_bytes()).expect("parse tab tsv");
        assert_eq!(
            parsed_tsv.kind,
            SourceKind::Csv {
                delimiter: b'\t',
                has_header: true
            }
        );
        assert_eq!(parsed_tsv.records.len(), 2);

        assert_eq!(
            parse_csv(b"title,username\n\"unclosed,alice").err(),
            Some(TransferError::Corrupted)
        );
        assert_eq!(
            parse_csv(b"title,username\n\"closed\"garbage,alice\n").err(),
            Some(TransferError::Corrupted)
        );
        assert_eq!(
            parse_csv(b"title;username\nGitHub;\"unclosed").err(),
            Some(TransferError::Corrupted)
        );
        assert_eq!(
            parse_csv(&[0xff, 0xfe, 0x00]).err(),
            Some(TransferError::NotUtf8)
        );
        assert_eq!(
            parse_csv(b"\xEF\xBB\xBF   \r\n\t  ").err(),
            Some(TransferError::EmptySource)
        );
        assert_eq!(
            parse_csv(b"title,username,password\n\n  ,  ,  \n\"\",\"\",\"\"\n").err(),
            Some(TransferError::EmptySource)
        );

        let too_wide = (0..=MAX_CSV_COLUMNS)
            .map(|idx| format!("c{idx}"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(
            parse_csv(format!("{too_wide}\n{too_wide}\n").as_bytes()).err(),
            Some(TransferError::ResourceLimit)
        );
    }

    #[test]
    fn drops_blank_rows_silently_and_preserves_exact_physical_line_numbers() {
        let mut raw = String::new();
        // Line 1: header
        raw.push_str("title,username,notes\n");
        // Lines 2..=18: blank lines of various shapes (empty, spaces, empty delimiters, empty quotes)
        for idx in 2..=18 {
            match idx % 4 {
                0 => raw.push('\n'),
                1 => raw.push_str("   \n"),
                2 => raw.push_str(" , , \n"),
                _ => raw.push_str("\"\",\"\",\"\"\n"),
            }
        }
        // Line 19..=21: logical row starting on physical line 19 (spans 3 physical lines)
        raw.push_str("FirstApp,alice,\"multiline\nnote\nend\"\n");
        // Lines 22..=26: 5 more blank physical lines
        for _ in 22..=26 {
            raw.push_str(",,\n");
        }
        // Line 27: second data row (also ragged: 2 cells instead of 3)
        raw.push_str("SecondApp,bob\n");

        let parsed = parse_csv(raw.as_bytes()).expect("parse sparse csv");
        let table = parsed.csv_table.as_ref().expect("csv_table present");
        assert_eq!(table.rows.len(), 3);
        assert_eq!(table.rows[0].line_number, 1);
        assert_eq!(table.rows[1].line_number, 19);
        assert_eq!(table.rows[2].line_number, 27);
        assert_eq!(table.rows[2].cells.len(), 3);
        assert_eq!(table.rows[2].cells[2].as_str(), "");

        assert_eq!(parsed.records.len(), 2);
        assert_eq!(parsed.records[0].record_label, "第 19 行");
        assert_eq!(parsed.records[1].record_label, "第 27 行");
    }

    #[test]
    fn resolves_single_value_collisions_by_priority_and_redacts_secret_samples() {
        let csv = concat!(
            "account,title,email,username,pass,password,origin,url,pin, ,extra_empty\n",
            "acct-1,Main Title,a@example.invalid,alice,synthetic-alt-pw,synthetic-main-pw,https://origin.example.invalid,https://main.example.invalid,4321,has-cell,\n",
        );
        let parsed = parse_csv(csv.as_bytes()).expect("parse collision csv");
        assert_eq!(
            targets_by_name(&parsed),
            vec![
                ("account", TargetSlot::CustomPlain),
                ("title", TargetSlot::Title),
                ("email", TargetSlot::CustomPlain),
                ("username", TargetSlot::Username),
                ("pass", TargetSlot::CustomPlain),
                ("password", TargetSlot::Password),
                ("origin", TargetSlot::CustomPlain),
                ("url", TargetSlot::Url),
                ("pin", TargetSlot::CustomPlain),
                ("第 10 列", TargetSlot::CustomPlain),
                ("extra_empty", TargetSlot::CustomPlain),
            ]
        );

        assert_eq!(
            parsed.slots[2].display_sample(TargetSlot::CustomPlain),
            Some("a@example.invalid".to_owned())
        );
        assert!(parsed.slots[4].source_secret);
        assert_eq!(
            parsed.slots[4].display_sample(TargetSlot::CustomPlain),
            Some(REDACTED_SAMPLE.to_owned()),
            "degraded password alias must keep source_secret redaction"
        );
        assert!(parsed.slots[5].source_secret);
        assert_eq!(
            parsed.slots[5].display_sample(TargetSlot::CustomPlain),
            Some(REDACTED_SAMPLE.to_owned())
        );
        assert!(parsed.slots[8].source_secret);
        assert_eq!(
            parsed.slots[8].display_sample(TargetSlot::CustomPlain),
            Some(REDACTED_SAMPLE.to_owned())
        );

        let empty_trailing = "title,username,\nApp,alice,\n";
        let parsed_trailing = parse_csv(empty_trailing.as_bytes()).expect("parse trailing empty");
        assert_eq!(parsed_trailing.slots[2].source_name, "第 3 列");
        assert_eq!(parsed_trailing.slots[2].default_target, TargetSlot::Ignore);
    }

    #[test]
    fn rebuild_toggles_header_flag_and_handles_single_row_headerless_csv() {
        let headerless = concat!(
            "GitHub,https://github.example.invalid,alice@example.invalid,synthetic-pw-h1,otpauth://totp/GitHub?secret=JBSWY3DPEHPK3PXP,primary note,team-a\n",
            "GitLab,https://gitlab.example.invalid,bob@example.invalid,synthetic-pw-h2,,backup note,team-b\n",
        );
        let parsed = parse_csv(headerless.as_bytes()).expect("parse headerless csv");
        assert_eq!(
            parsed.kind,
            SourceKind::Csv {
                delimiter: b',',
                has_header: false
            }
        );
        assert_eq!(parsed.records.len(), 2);
        assert_eq!(parsed.records[0].record_label, "第 1 行");
        assert_eq!(
            targets_by_name(&parsed),
            vec![
                ("第 1 列", TargetSlot::Title),
                ("第 2 列", TargetSlot::Url),
                ("第 3 列", TargetSlot::Username),
                ("第 4 列", TargetSlot::Password),
                ("第 5 列", TargetSlot::Totp),
                ("第 6 列", TargetSlot::Notes),
                ("第 7 列", TargetSlot::CustomPlain),
            ]
        );
        assert!(parsed.slots[3].source_secret);
        assert!(parsed.slots[4].source_secret);

        let table = parsed.csv_table.as_ref().expect("csv_table retained");
        let as_header = rebuild_csv_with_header(table, true).expect("toggle header on");
        assert_eq!(
            as_header.kind,
            SourceKind::Csv {
                delimiter: b',',
                has_header: true
            }
        );
        assert_eq!(as_header.records.len(), 1);
        assert_eq!(as_header.records[0].record_label, "第 2 行");
        assert_eq!(as_header.slots[0].source_name, "GitHub");

        let back_to_headerless =
            rebuild_csv_with_header(as_header.csv_table.as_ref().unwrap(), false)
                .expect("toggle header off");
        assert_eq!(back_to_headerless.records.len(), 2);
        assert_eq!(back_to_headerless.slots[0].source_name, "第 1 列");

        let one_row =
            "Standalone,alice@example.invalid,synthetic-pw-single,https://single.example.invalid\n";
        let parsed_one = parse_csv(one_row.as_bytes()).expect("parse 1-row headerless");
        assert_eq!(
            parsed_one.kind,
            SourceKind::Csv {
                delimiter: b',',
                has_header: false
            }
        );
        assert_eq!(parsed_one.records.len(), 1);
        let toggled_one = rebuild_csv_with_header(parsed_one.csv_table.as_ref().unwrap(), true)
            .expect("1-row header toggle must not error");
        assert!(toggled_one.records.is_empty());
    }

    #[test]
    fn enforces_max_entries_and_max_text_bytes_caps() {
        let mut at_limit = String::from("title,password\n");
        for idx in 0..MAX_IMPORT_ENTRIES {
            at_limit.push_str(&format!("Item{idx},synthetic-pw\n"));
        }
        let ok = parse_csv(at_limit.as_bytes()).expect("MAX_IMPORT_ENTRIES data rows allowed");
        assert_eq!(ok.records.len(), MAX_IMPORT_ENTRIES);
        assert_eq!(
            rebuild_csv_with_header(ok.csv_table.as_ref().unwrap(), false).err(),
            Some(TransferError::TooManyItems)
        );

        at_limit.push_str("Overflow,synthetic-pw\n");
        assert_eq!(
            parse_csv(at_limit.as_bytes()).err(),
            Some(TransferError::TooManyItems)
        );

        let oversized = vec![b'a'; MAX_IMPORT_TEXT_BYTES + 1];
        assert_eq!(parse_csv(&oversized).err(), Some(TransferError::TooLarge));
    }
}
