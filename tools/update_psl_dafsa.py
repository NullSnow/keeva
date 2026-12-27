#!/usr/bin/env python3
"""Compile Mozilla public_suffix_list.dat into a compact DAFSA binary table.

Binary format (little-endian, safe zero-allocation lookup):
- Magic: b"KVPSL001" (8 bytes)
- Node count: u32
- Edge count: u32
- String pool length: u32
- Node table (node_count entries, 8 bytes each):
    - first_edge: u32 (index into edge table)
    - edge_count: u16 (number of sorted outgoing edges)
    - flags: u8 (bit 0 = exact rule, bit 1 = wildcard rule `*.key`, bit 2 = exception rule `!key`)
    - reserved: u8 (0)
- Edge table (edge_count entries, 8 bytes each):
    - label_offset: u32 (offset into string pool)
    - target_node: u32 (index into node table)
    (Wait: edge label length is encoded as a u8 prefix inside the string pool,
    or packed into label_offset? We pack: offset_and_len or 1-byte length prefix
    in string pool! Using a 1-byte length prefix in string pool keeps every edge
    strictly 8 bytes and supports labels up to 255 bytes.)
- String pool: raw bytes of length-prefixed ASCII lowercase labels (len: u8, bytes[len]).

Labels are stored in reverse order (TLD -> subdomain) matching domain suffix lookup.
Identical subtrees (flags + outgoing edges) are deduplicated bottom-up (DAFSA minimization).
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import urllib.request

DEFAULT_URL = 'https://publicsuffix.org/list/public_suffix_list.dat'
MAGIC = b'KVPSL001'

FLAG_EXACT = 1
FLAG_WILDCARD = 2
FLAG_EXCEPTION = 4


def _normalize_label(label: str) -> str:
    label = label.strip()
    if not label:
        raise ValueError('Empty PSL label')
    if label == '*':
        return '*'
    if label.isascii():
        return label.lower()
    return label.encode('idna').decode('ascii').lower()


def _normalize_domain(domain: str) -> tuple[str, ...]:
    labels = [_normalize_label(part) for part in domain.split('.')]
    return tuple(labels)


def parse_psl(text: str) -> tuple[dict[tuple[str, ...], int], dict[str, int]]:
    """Parse PSL text into a map of reversed label tuples -> 3-bit flag mask."""
    rules: dict[tuple[str, ...], int] = {}
    stats = {
        'total_rules': 0,
        'icann_rules': 0,
        'private_rules': 0,
        'wildcard_rules': 0,
        'exception_rules': 0,
    }
    section = 'unknown'
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if line.startswith('//'):
            if '===BEGIN ICANN DOMAINS===' in line:
                section = 'icann'
            elif '===END ICANN DOMAINS===' in line:
                section = 'unknown'
            elif '===BEGIN PRIVATE DOMAINS===' in line:
                section = 'private'
            elif '===END PRIVATE DOMAINS===' in line:
                section = 'unknown'
            continue
        token = line.split()[0]
        if token.startswith('!'):
            flag = FLAG_EXCEPTION
            domain = token[1:]
            stats['exception_rules'] += 1
        elif token.startswith('*.'):
            flag = FLAG_WILDCARD
            domain = token[2:]
            stats['wildcard_rules'] += 1
        else:
            flag = FLAG_EXACT
            domain = token
        if not domain or '*' in domain:
            raise ValueError(f'Unsupported PSL rule syntax: {token!r}')
        labels = _normalize_domain(domain)
        rev = tuple(reversed(labels))
        rules[rev] = rules.get(rev, 0) | flag
        stats['total_rules'] += 1
        if section == 'icann':
            stats['icann_rules'] += 1
        elif section == 'private':
            stats['private_rules'] += 1
    return rules, stats


class _TrieNode:
    __slots__ = ('flags', 'children')

    def __init__(self) -> None:
        self.flags = 0
        self.children: dict[str, _TrieNode] = {}


def build_dafsa(rules: dict[tuple[str, ...], int]) -> bytes:
    """Build a minimized bottom-up DAFSA in the KVPSL001 binary format."""
    root = _TrieNode()
    for rev_labels, flags in rules.items():
        node = root
        for label in rev_labels:
            nxt = node.children.get(label)
            if nxt is None:
                nxt = _TrieNode()
                node.children[label] = nxt
            node = nxt
        node.flags |= flags

    # Bottom-up minimization by canonical node signature: (flags, tuple((label, target_id)...))
    sig_to_id: dict[tuple[int, tuple[tuple[str, int], ...]], int] = {}
    nodes: list[tuple[int, list[tuple[str, int]]]] = []

    def intern(node: _TrieNode) -> int:
        children_sig: list[tuple[str, int]] = []
        for label in sorted(node.children.keys()):
            child_id = intern(node.children[label])
            children_sig.append((label, child_id))
        key = (node.flags, tuple(children_sig))
        existing = sig_to_id.get(key)
        if existing is not None:
            return existing
        node_id = len(nodes)
        sig_to_id[key] = node_id
        nodes.append((node.flags, children_sig))
        return node_id

    root_id = intern(root)
    # Reorder so root is always node 0 (swap root_id with 0 and remap target IDs).
    if root_id != 0:
        remap = list(range(len(nodes)))
        remap[0], remap[root_id] = root_id, 0
        nodes[0], nodes[root_id] = nodes[root_id], nodes[0]
        nodes = [
            (flags, [(label, remap[tid]) for label, tid in children])
            for flags, children in nodes
        ]

    # Pack string pool (unique length-prefixed UTF-8/ASCII labels).
    label_offsets: dict[str, int] = {}
    pool = bytearray()
    for _, children in nodes:
        for label, _ in children:
            if label not in label_offsets:
                encoded = label.encode('ascii')
                if not encoded or len(encoded) > 255:
                    raise ValueError(f'Label length out of range: {label!r}')
                label_offsets[label] = len(pool)
                pool.append(len(encoded))
                pool.extend(encoded)

    # Pack node table and edge table.
    node_bytes = bytearray()
    edge_bytes = bytearray()
    edge_count = 0
    for flags, children in nodes:
        if len(children) > 0xFFFF:
            raise ValueError(f'Node exceeds u16 edge count: {len(children)}')
        node_bytes.extend(struct.pack('<IHBB', edge_count, len(children), flags, 0))
        for label, target_id in children:
            edge_bytes.extend(struct.pack('<II', label_offsets[label], target_id))
            edge_count += 1

    header = struct.pack('<8sIII', MAGIC, len(nodes), edge_count, len(pool))
    return header + bytes(node_bytes) + bytes(edge_bytes) + bytes(pool)


def _lookup_test(blob: bytes, rev_labels: tuple[str, ...]) -> int:
    magic, node_count, edge_count, pool_len = struct.unpack_from('<8sIII', blob, 0)
    assert magic == MAGIC
    node_base = 20
    edge_base = node_base + node_count * 8
    pool_base = edge_base + edge_count * 8
    assert pool_base + pool_len == len(blob)

    node_id = 0
    for label in rev_labels:
        target = label.encode('ascii')
        first_edge, count, _, _ = struct.unpack_from('<IHBB', blob, node_base + node_id * 8)
        lo, hi = 0, count
        found = None
        while lo < hi:
            mid = (lo + hi) // 2
            lbl_off, next_id = struct.unpack_from('<II', blob, edge_base + (first_edge + mid) * 8)
            slen = blob[pool_base + lbl_off]
            sval = blob[pool_base + lbl_off + 1 : pool_base + lbl_off + 1 + slen]
            if sval == target:
                found = next_id
                break
            if sval < target:
                lo = mid + 1
            else:
                hi = mid
        if found is None:
            return 0
        node_id = found
    _, _, flags, _ = struct.unpack_from('<IHBB', blob, node_base + node_id * 8)
    return flags


def compile_psl_bytes(raw_text: str, source_url: str) -> tuple[bytes, dict[str, object]]:
    rules, stats = parse_psl(raw_text)
    blob = build_dafsa(rules)
    for rev_labels, expected_flags in rules.items():
        actual = _lookup_test(blob, rev_labels)
        if actual != expected_flags:
            raise RuntimeError(
                f'DAFSA self-check failed for {rev_labels}: expected {expected_flags}, got {actual}'
            )
    meta: dict[str, object] = {
        'source_url': source_url,
        'license': 'MPL-2.0',
        'source_sha256': hashlib.sha256(raw_text.encode('utf-8')).hexdigest(),
        'output_file': 'psl.dafsa',
        'output_bytes': len(blob),
        'output_sha256': hashlib.sha256(blob).hexdigest(),
        'stats': stats,
        'unique_rule_keys': len(rules),
    }
    return blob, meta


def main(argv: list[str] | None = None) -> int:
    repo_root = Path(__file__).resolve().parents[1]
    default_out = repo_root / 'crates/keeva_core/resources/psl.dafsa'
    default_meta = repo_root / 'crates/keeva_core/resources/PSL_SOURCE.json'
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--input', type=Path, help='Local public_suffix_list.dat path')
    parser.add_argument('--url', default=DEFAULT_URL, help='Source URL when downloading')
    parser.add_argument('--output', type=Path, default=default_out)
    parser.add_argument('--metadata', type=Path, default=default_meta)
    args = parser.parse_args(argv)

    if args.input is not None:
        raw_text = args.input.read_text(encoding='utf-8')
        source_url = args.url
    else:
        with urllib.request.urlopen(args.url, timeout=30) as resp:
            raw_text = resp.read().decode('utf-8')
        source_url = args.url

    blob, meta = compile_psl_bytes(raw_text, source_url)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(blob)
    args.metadata.parent.mkdir(parents=True, exist_ok=True)
    args.metadata.write_text(json.dumps(meta, indent=2) + '\n', encoding='utf-8')
    print(f'Wrote {args.output} ({len(blob):,d} bytes, {meta["unique_rule_keys"]} keys)')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
