//! Compact Public Suffix List lookup backed by `resources/psl.dafsa`.
//!
//! Regenerate with `python3 -B tools/update_psl_dafsa.py`.

const DAFSA_MAGIC: &[u8; 8] = b"KVPSL001";
const HEADER_LEN: usize = 20;
const NODE_LEN: usize = 8;
const EDGE_LEN: usize = 8;

const FLAG_EXACT: u8 = 1;
const FLAG_WILDCARD: u8 = 2;
const FLAG_EXCEPTION: u8 = 4;

static PSL_DAFSA: &[u8] = include_bytes!("../resources/psl.dafsa");

struct Dafsa<'a> {
    data: &'a [u8],
    node_count: usize,
    edge_base: usize,
    pool_base: usize,
    pool_len: usize,
}

impl<'a> Dafsa<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        if data.len() < HEADER_LEN || &data[0..8] != DAFSA_MAGIC {
            return None;
        }
        let node_count = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
        let edge_count = u32::from_le_bytes(data[12..16].try_into().ok()?) as usize;
        let pool_len = u32::from_le_bytes(data[16..20].try_into().ok()?) as usize;
        let nodes_bytes = node_count.checked_mul(NODE_LEN)?;
        let edges_bytes = edge_count.checked_mul(EDGE_LEN)?;
        let edge_base = HEADER_LEN.checked_add(nodes_bytes)?;
        let pool_base = edge_base.checked_add(edges_bytes)?;
        let total = pool_base.checked_add(pool_len)?;
        if total != data.len() || node_count == 0 {
            return None;
        }
        Some(Self {
            data,
            node_count,
            edge_base,
            pool_base,
            pool_len,
        })
    }

    fn node(&self, index: usize) -> Option<(usize, usize, u8)> {
        if index >= self.node_count {
            return None;
        }
        let off = HEADER_LEN + index * NODE_LEN;
        let first_edge = u32::from_le_bytes(self.data.get(off..off + 4)?.try_into().ok()?) as usize;
        let edge_count =
            u16::from_le_bytes(self.data.get(off + 4..off + 6)?.try_into().ok()?) as usize;
        let flags = *self.data.get(off + 6)?;
        Some((first_edge, edge_count, flags))
    }

    fn edge(&self, edge_index: usize) -> Option<(&'a [u8], usize)> {
        let off = self
            .edge_base
            .checked_add(edge_index.checked_mul(EDGE_LEN)?)?;
        let lbl_off = u32::from_le_bytes(self.data.get(off..off + 4)?.try_into().ok()?) as usize;
        let target = u32::from_le_bytes(self.data.get(off + 4..off + 8)?.try_into().ok()?) as usize;
        if lbl_off >= self.pool_len || target >= self.node_count {
            return None;
        }
        let len_pos = self.pool_base.checked_add(lbl_off)?;
        let slen = *self.data.get(len_pos)? as usize;
        let str_start = len_pos.checked_add(1)?;
        let str_end = str_start.checked_add(slen)?;
        let label = self.data.get(str_start..str_end)?;
        Some((label, target))
    }

    fn step(&self, node_index: usize, label: &[u8]) -> Option<usize> {
        let (first_edge, edge_count, _) = self.node(node_index)?;
        let mut lo = 0usize;
        let mut hi = edge_count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (edge_label, target) = self.edge(first_edge + mid)?;
            match cmp_ascii_lower(edge_label, label) {
                core::cmp::Ordering::Equal => return Some(target),
                core::cmp::Ordering::Less => lo = mid + 1,
                core::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }

    fn flags(&self, node_index: usize) -> u8 {
        self.node(node_index)
            .map(|(_, _, flags)| flags)
            .unwrap_or(0)
    }
}

/// Compare lowercase ASCII `edge_label` against potentially mixed-case `label`.
fn cmp_ascii_lower(edge_label: &[u8], label: &[u8]) -> core::cmp::Ordering {
    let min_len = edge_label.len().min(label.len());
    let mut i = 0;
    while i < min_len {
        let a = edge_label[i];
        let b = label[i].to_ascii_lowercase();
        if a != b {
            return a.cmp(&b);
        }
        i += 1;
    }
    edge_label.len().cmp(&label.len())
}

/// Returns the registrable domain (eTLD+1) of `input`, or `None` if `input` is
/// empty, malformed, a single label, or itself a public suffix.
///
/// Mirrors `psl::domain_str` behavior across both ICANN and Private PSL rules.
pub(crate) fn domain_str(input: &str) -> Option<&str> {
    let dafsa = Dafsa::parse(PSL_DAFSA)?;
    domain_str_with(dafsa, input)
}

fn domain_str_with<'a>(dafsa: Dafsa<'_>, input: &'a str) -> Option<&'a str> {
    if input.is_empty() {
        return None;
    }
    let bytes = input.as_bytes();
    let trimmed = if bytes.last() == Some(&b'.') {
        &input[..input.len() - 1]
    } else {
        input
    };
    if trimmed.is_empty() || trimmed.starts_with('.') || trimmed.ends_with('.') {
        return None;
    }
    // Reject any empty label (e.g. "a..b.com") or IPv4-only strings.
    let mut label_starts = [0usize; 128];
    let mut label_ends = [0usize; 128];
    let mut label_count = 0usize;
    let trimmed_bytes = trimmed.as_bytes();
    let mut start = 0usize;
    for (i, &b) in trimmed_bytes.iter().enumerate() {
        if b == b'.' {
            if i == start || label_count >= label_starts.len() {
                return None;
            }
            label_starts[label_count] = start;
            label_ends[label_count] = i;
            label_count += 1;
            start = i + 1;
        }
    }
    if start >= trimmed_bytes.len() || label_count >= label_starts.len() {
        return None;
    }
    label_starts[label_count] = start;
    label_ends[label_count] = trimmed_bytes.len();
    label_count += 1;

    // A single label has no registrable domain.
    if label_count < 2 {
        return None;
    }

    // Walk from TLD towards the leftmost label (reversed), tracking the
    // prevailing rule length (in labels) for the public suffix.
    // Default prevailing rule is `*`, so the TLD (1 label) is always a suffix.
    let mut suffix_labels: usize = 1;
    let mut node = 0usize;
    let mut prev_flags = 0u8;
    for depth in 0..label_count {
        let idx = label_count - 1 - depth;
        let lbl = &trimmed_bytes[label_starts[idx]..label_ends[idx]];
        // Wildcard rule on parent matches this label (unless overridden below).
        if depth >= 1 && (prev_flags & FLAG_WILDCARD) != 0 {
            suffix_labels = depth + 1;
        }
        let Some(next) = dafsa.step(node, lbl) else {
            break;
        };
        let flags = dafsa.flags(next);
        if (flags & FLAG_EXCEPTION) != 0 {
            // Exception rule `!a.b.c` has highest priority: public suffix is `b.c`.
            suffix_labels = depth;
            break;
        }
        if (flags & FLAG_EXACT) != 0 {
            suffix_labels = depth + 1;
        }
        prev_flags = flags;
        node = next;
    }

    // If the entire host is a public suffix, there is no registrable domain.
    if label_count <= suffix_labels {
        return None;
    }
    let reg_start = label_starts[label_count - 1 - suffix_labels];
    Some(&trimmed[reg_start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_icann_private_wildcard_exception_and_unknown_tlds() {
        assert_eq!(domain_str("example.com"), Some("example.com"));
        assert_eq!(domain_str("sub.example.com"), Some("example.com"));
        assert_eq!(domain_str("WWW.EXAMPLE.COM."), Some("EXAMPLE.COM"));
        assert_eq!(domain_str("com"), None);
        assert_eq!(domain_str("com."), None);
        assert_eq!(domain_str("co.uk"), None);
        assert_eq!(domain_str("auth.example.co.uk"), Some("example.co.uk"));
        assert_eq!(domain_str("a.github.io"), Some("a.github.io"));
        assert_eq!(domain_str("sub.a.github.io"), Some("a.github.io"));
        assert_eq!(domain_str("github.io"), None);
        assert_eq!(domain_str("foo.unknown"), Some("foo.unknown"));
        assert_eq!(domain_str("a.b.unknown"), Some("b.unknown"));
        assert_eq!(domain_str("unknown"), None);
        assert_eq!(domain_str(""), None);
        assert_eq!(domain_str("."), None);
        assert_eq!(domain_str(".example.com"), None);
        assert_eq!(domain_str("a..b.com"), None);
        assert_eq!(domain_str("example.com.."), None);
        assert_eq!(domain_str("localhost"), None);
        // Wildcard & exception rule (`*.ck`, `!www.ck`)
        assert_eq!(domain_str("www.ck"), Some("www.ck"));
        assert_eq!(domain_str("sub.www.ck"), Some("www.ck"));
        assert_eq!(domain_str("foo.ck"), None);
        assert_eq!(domain_str("bar.foo.ck"), Some("bar.foo.ck"));
    }

    #[test]
    fn rejects_malformed_dafsa_blobs_without_panicking() {
        assert!(Dafsa::parse(b"").is_none());
        assert!(Dafsa::parse(b"BADMAGIC\0\0\0\0\0\0\0\0\0\0\0\0").is_none());
        assert!(Dafsa::parse(PSL_DAFSA).is_some());
        let mut truncated = PSL_DAFSA[..PSL_DAFSA.len() - 1].to_vec();
        assert!(Dafsa::parse(&truncated).is_none());
        truncated.clear();
        assert!(Dafsa::parse(&truncated).is_none());
    }

    #[test]
    fn handles_deeply_nested_and_edge_inputs() {
        let deep = format!("{}example.com", "a.".repeat(130));
        assert_eq!(domain_str(&deep), None);
        assert_eq!(domain_str("a.b.c"), Some("b.c"));
    }
}
