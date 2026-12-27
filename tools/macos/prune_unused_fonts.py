#!/usr/bin/env python3
"""Prune unused non-Apple fonts from macOS App.framework flutter_assets.

Removes `assets/fonts/{misans_10k,misans_latin,geist_mono}/` and updates
`FontManifest.json`, `AssetManifest.bin` (StandardMessageCodec), and optional
`AssetManifest.json` in place. Safe to run repeatedly (idempotent).
"""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import struct
import sys

PRUNED_PREFIXES = (
    'assets/fonts/misans_10k/',
    'assets/fonts/misans_latin/',
    'assets/fonts/geist_mono/',
)


def _is_pruned(path: str) -> bool:
    return any(path.startswith(prefix) for prefix in PRUNED_PREFIXES)


def _resolve_flutter_assets(target: Path) -> Path:
    candidates = (
        target / 'Versions/A/Resources/flutter_assets',
        target / 'Resources/flutter_assets',
        target,
    )
    for candidate in candidates:
        if candidate.is_dir() and (candidate / 'AssetManifest.bin').is_file():
            return candidate
    raise FileNotFoundError(f'flutter_assets directory not found under {target}')


# Minimal Flutter StandardMessageCodec reader/writer for AssetManifest.bin.
class _Reader:
    def __init__(self, data: bytes) -> None:
        self.data = data
        self.pos = 0

    def read_u8(self) -> int:
        val = self.data[self.pos]
        self.pos += 1
        return val

    def read_bytes(self, n: int) -> bytes:
        end = self.pos + n
        if end > len(self.data):
            raise ValueError('Truncated StandardMessageCodec payload')
        chunk = self.data[self.pos:end]
        self.pos = end
        return chunk

    def read_size(self) -> int:
        first = self.read_u8()
        if first < 254:
            return first
        if first == 254:
            return struct.unpack('<H', self.read_bytes(2))[0]
        return struct.unpack('<I', self.read_bytes(4))[0]

    def align(self, alignment: int) -> None:
        rem = self.pos % alignment
        if rem:
            self.read_bytes(alignment - rem)

    def read_value(self) -> object:
        tag = self.read_u8()
        if tag == 0:
            return None
        if tag == 1:
            return True
        if tag == 2:
            return False
        if tag == 3:
            return ('i32', struct.unpack('<i', self.read_bytes(4))[0])
        if tag == 4:
            return ('i64', struct.unpack('<q', self.read_bytes(8))[0])
        if tag == 6:
            self.align(8)
            return ('f64', struct.unpack('<d', self.read_bytes(8))[0])
        if tag == 7:
            size = self.read_size()
            return self.read_bytes(size).decode('utf-8')
        if tag == 8:
            size = self.read_size()
            return ('u8list', self.read_bytes(size))
        if tag == 9:
            size = self.read_size()
            self.align(4)
            return ('i32list', self.read_bytes(size * 4))
        if tag == 10:
            size = self.read_size()
            self.align(8)
            return ('i64list', self.read_bytes(size * 8))
        if tag == 11:
            size = self.read_size()
            self.align(8)
            return ('f64list', self.read_bytes(size * 8))
        if tag == 12:
            size = self.read_size()
            return [self.read_value() for _ in range(size)]
        if tag == 13:
            size = self.read_size()
            return [(self.read_value(), self.read_value()) for _ in range(size)]
        raise ValueError(f'Unsupported StandardMessageCodec tag: {tag}')


def _write_size(buf: bytearray, size: int) -> None:
    if size < 254:
        buf.append(size)
    elif size <= 0xFFFF:
        buf.append(254)
        buf.extend(struct.pack('<H', size))
    else:
        buf.append(255)
        buf.extend(struct.pack('<I', size))


def _align_write(buf: bytearray, alignment: int) -> None:
    rem = len(buf) % alignment
    if rem:
        buf.extend(b'\x00' * (alignment - rem))


def _write_value(buf: bytearray, value: object) -> None:
    if value is None:
        buf.append(0)
    elif value is True:
        buf.append(1)
    elif value is False:
        buf.append(2)
    elif isinstance(value, str):
        encoded = value.encode('utf-8')
        buf.append(7)
        _write_size(buf, len(encoded))
        buf.extend(encoded)
    elif isinstance(value, list):
        # Maps are preserved as list of (key, value) tuples? Differentiate via tuple check:
        if all(isinstance(item, tuple) and len(item) == 2 for item in value) and value:
            # Handled explicitly via ('map', pairs) below.
            pass
        buf.append(12)
        _write_size(buf, len(value))
        for item in value:
            _write_value(buf, item)
    elif isinstance(value, tuple):
        kind = value[0]
        if kind == 'i32':
            buf.append(3)
            buf.extend(struct.pack('<i', value[1]))
        elif kind == 'i64':
            buf.append(4)
            buf.extend(struct.pack('<q', value[1]))
        elif kind == 'f64':
            buf.append(6)
            _align_write(buf, 8)
            buf.extend(struct.pack('<d', value[1]))
        elif kind == 'u8list':
            buf.append(8)
            _write_size(buf, len(value[1]))
            buf.extend(value[1])
        elif kind == 'i32list':
            buf.append(9)
            _write_size(buf, len(value[1]) // 4)
            _align_write(buf, 4)
            buf.extend(value[1])
        elif kind == 'i64list':
            buf.append(10)
            _write_size(buf, len(value[1]) // 8)
            _align_write(buf, 8)
            buf.extend(value[1])
        elif kind == 'f64list':
            buf.append(11)
            _write_size(buf, len(value[1]) // 8)
            _align_write(buf, 8)
            buf.extend(value[1])
        elif kind == 'map':
            pairs = value[1]
            buf.append(13)
            _write_size(buf, len(pairs))
            for k, v in pairs:
                _write_value(buf, k)
                _write_value(buf, v)
        else:
            raise ValueError(f'Unsupported encoded tuple tag: {kind}')
    else:
        raise ValueError(f'Unsupported StandardMessageCodec value: {type(value)!r}')


def decode_standard_codec(data: bytes) -> object:
    reader = _Reader(data)
    value = _tag_maps(reader.read_value())
    if reader.pos != len(data):
        raise ValueError('Trailing bytes in StandardMessageCodec payload')
    return value


def _tag_maps(val: object) -> object:
    # _Reader returns map entries as list of 2-tuples; re-tag them explicitly.
    if isinstance(val, list):
        if val and all(isinstance(item, tuple) and len(item) == 2 and item[0] not in ('i32', 'i64', 'f64', 'u8list', 'i32list', 'i64list', 'f64list', 'map') for item in val):
            return ('map', [(_tag_maps(k), _tag_maps(v)) for k, v in val])
        return [_tag_maps(item) for item in val]
    return val


def _decode_manifest_map(data: bytes) -> list[tuple[object, object]]:
    reader = _Reader(data)
    tag = reader.read_u8()
    if tag != 13:
        raise ValueError(f'Expected AssetManifest.bin root map (tag 13), got {tag}')
    size = reader.read_size()
    pairs: list[tuple[object, object]] = []
    for _ in range(size):
        k = _tag_maps(reader.read_value())
        v = _tag_maps(reader.read_value())
        pairs.append((k, v))
    if reader.pos != len(data):
        raise ValueError('Trailing bytes in AssetManifest.bin')
    return pairs


def encode_manifest_map(pairs: list[tuple[object, object]]) -> bytes:
    buf = bytearray()
    _write_value(buf, ('map', pairs))
    return bytes(buf)


def prune_fonts(framework_or_assets: Path) -> int:
    assets_dir = _resolve_flutter_assets(framework_or_assets)
    removed = 0
    for prefix in PRUNED_PREFIXES:
        target_dir = assets_dir / prefix.rstrip('/')
        if target_dir.is_dir():
            shutil.rmtree(target_dir)
            removed += 1
    fonts_root = assets_dir / 'assets/fonts'
    if fonts_root.is_dir() and not any(fonts_root.iterdir()):
        fonts_root.rmdir()

    font_manifest = assets_dir / 'FontManifest.json'
    if font_manifest.is_file():
        families = json.loads(font_manifest.read_text(encoding='utf-8'))
        filtered_families = []
        for family in families:
            fonts = [
                entry for entry in family.get('fonts', [])
                if not _is_pruned(str(entry.get('asset', '')))
            ]
            if fonts:
                filtered_families.append({**family, 'fonts': fonts})
        font_manifest.write_text(
            json.dumps(filtered_families, separators=(',', ':')),
            encoding='utf-8',
        )

    asset_manifest_bin = assets_dir / 'AssetManifest.bin'
    if asset_manifest_bin.is_file():
        pairs = _decode_manifest_map(asset_manifest_bin.read_bytes())
        filtered_pairs = [
            (k, v) for k, v in pairs
            if not (isinstance(k, str) and _is_pruned(k))
        ]
        asset_manifest_bin.write_bytes(encode_manifest_map(filtered_pairs))

    asset_manifest_json = assets_dir / 'AssetManifest.json'
    if asset_manifest_json.is_file():
        mapping = json.loads(asset_manifest_json.read_text(encoding='utf-8'))
        filtered = {k: v for k, v in mapping.items() if not _is_pruned(k)}
        asset_manifest_json.write_text(
            json.dumps(filtered, separators=(',', ':')),
            encoding='utf-8',
        )
    return removed


def main(argv: list[str] | None = None) -> int:
    if argv is None:
        argv = sys.argv[1:]
    if len(argv) != 1:
        print('Usage: prune_unused_fonts.py <App.framework|flutter_assets>', file=sys.stderr)
        return 2
    target = Path(argv[0])
    removed = prune_fonts(target)
    print(f'Pruned {removed} unused font director{"y" if removed == 1 else "ies"} from {target}')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
