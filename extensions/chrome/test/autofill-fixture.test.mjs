import test from 'node:test';
import assert from 'node:assert/strict';
import '../forms.js';
import {
  initTestProtocol,
  inspectCaptureFormWithWasm,
  inspectFormsWithWasm,
  installWasmFetch,
} from './helpers/wasm.mjs';
import { probeTotpQr } from '../crypto/noise.mjs';
import { CATEGORIES, SCENARIOS, SYNTHETIC_SAMPLE } from '../../../tests/fixtures/autofill/scenarios.js';
import {
  buildTotpUri,
  generateTotp,
  randomSyntheticBase32,
  renderQrLuma,
  renderQrSvg,
  verifyTotp,
} from '../../../tests/fixtures/autofill/qr.js';

const { editable, extractFieldInput, materializeForm, planFor, fallbackPlanFromRole } = globalThis.KeevaForms;

function toMockInput(field) {
  return {
    type: field.type || 'text',
    name: field.name || '',
    id: field.id || '',
    autocomplete: field.autocomplete || '',
    placeholder: field.placeholder || '',
    ariaLabel: field.ariaLabel || '',
    labels: field.label ? [{ textContent: field.label }] : [],
    inputMode: field.inputMode || '',
    pattern: field.pattern || '',
    maxLength: Number.isInteger(field.maxLength) ? field.maxLength : -1,
    disabled: Boolean(field.disabled),
    readOnly: Boolean(field.readOnly),
    hidden: Boolean(field.hidden),
    closest(selector) {
      if (field.inertParent && selector.includes('[inert]')) return {};
      return null;
    },
    getBoundingClientRect() {
      return field.hidden ? { width: 0, height: 0 } : { width: 220, height: 34 };
    },
    checkVisibility() {
      return !field.hidden;
    },
  };
}

function buildContext(formSpec) {
  const controlLabels = [
    formSpec.heading,
    formSpec.submitLabel,
    ...(formSpec.secondaryLinks || []),
  ].filter(Boolean);
  const attrs = formSpec.ownerAttrs || {};
  const ownerMeta = [attrs.id, attrs.name, attrs.action, attrs['aria-label']].filter(Boolean);
  return {
    path: '/autofill/',
    controlLabels,
    ownerMeta,
  };
}

test('autofill fixture registry has valid category counts and unique scenario IDs', () => {
  const seen = new Set();
  for (const s of SCENARIOS) {
    assert.ok(s.id && !seen.has(s.id), `duplicate or empty id: ${s.id}`);
    seen.add(s.id);
    assert.ok(s.title && s.expected && s.kind, `incomplete scenario ${s.id}`);
  }
  const allCat = CATEGORIES.find((c) => c.id === 'all');
  assert.equal(allCat.count, SCENARIOS.length);
  for (const cat of CATEGORIES) {
    if (cat.id === 'all') continue;
    const actual = SCENARIOS.filter((s) => s.category === cat.id).length;
    assert.equal(actual, cat.count, `category ${cat.id} count mismatch`);
  }
});

test('every autofill fixture form aligns with real Rust WASM form classifier', async () => {
  await initTestProtocol();

  const entries = [];
  for (const scenario of SCENARIOS) {
    for (const formSpec of scenario.forms || []) {
      entries.push({ tag: `${scenario.id} (${formSpec.label})`, formSpec });
    }
    for (const [idx, stepSpec] of (scenario.steps || []).entries()) {
      entries.push({ tag: `${scenario.id} step ${idx + 1}`, formSpec: stepSpec });
    }
  }
  assert.ok(entries.length >= 22, `expected at least 22 form specs, got ${entries.length}`);

  for (const { tag, formSpec } of entries) {
    const visible = formSpec.fields.map(toMockInput).filter(editable);
    const reply = await inspectFormsWithWasm({
      groups: [
        {
          context: buildContext(formSpec),
          fields: visible.map(extractFieldInput),
        },
      ],
      fallbackField: null,
    });
    const res = reply.groups[0];
    const exp = formSpec.expect;

    assert.equal(res.username, exp.username, `${tag}: username mismatch`);
    assert.equal(res.password, exp.password, `${tag}: password mismatch`);
    assert.equal(res.totp, exp.totp, `${tag}: totp mismatch`);
    assert.deepEqual(res.totpCells ?? null, exp.totpCells ?? null, `${tag}: totpCells mismatch`);
    assert.deepEqual(res.explicitTotp ?? [], exp.explicitTotp ?? [], `${tag}: explicitTotp mismatch`);

    const form = materializeForm(visible, res);
    const primaryIdx = exp.username ?? exp.password ?? exp.totp;
    if (exp.fieldSet === null) {
      assert.deepEqual(form, {}, `${tag}: negative form must not materialize`);
    } else {
      assert.notEqual(primaryIdx, null, `${tag}: expected primary field index`);
      const planned = planFor(form, visible[primaryIdx]);
      assert.ok(planned, `${tag}: expected planFor primary field`);
      assert.equal(planned.fieldSet, exp.fieldSet, `${tag}: fieldSet mismatch`);
    }

    if (formSpec.expectCapture) {
      const cap = await inspectCaptureFormWithWasm({
        context: buildContext(formSpec),
        fields: visible.map(extractFieldInput),
      });
      assert.deepEqual(cap, formSpec.expectCapture, `${tag}: capture classification mismatch`);
    }
  }
});

test('fallback scenario F1 fields match real Rust WASM fallback role classification', async () => {
  await initTestProtocol();
  const f1 = SCENARIOS.find((s) => s.id === 'F1');
  assert.ok(f1 && Array.isArray(f1.fallbackChecks));
  const inputs = f1.forms[0].fields.map(toMockInput);

  for (const check of f1.fallbackChecks) {
    const field = inputs[check.fieldIndex];
    const reply = await inspectFormsWithWasm({
      groups: [],
      fallbackField: extractFieldInput(field),
    });
    assert.equal(reply.fallback, check.expectRole, `F1 field[${check.fieldIndex}] fallback role mismatch`);
    const plan = fallbackPlanFromRole(field, reply.fallback);
    if (check.expectRole === null) {
      assert.equal(plan, null);
    } else {
      assert.equal(plan.fieldSet, check.expectRole);
    }
  }
});

test('autofill fixture QR generator is decoded by real Rust WASM probeTotpQr and passes RFC 6238', async () => {
  const restore = installWasmFetch();
  try {
    const defaultUri = buildTotpUri({
      issuer: SYNTHETIC_SAMPLE.issuer,
      account: SYNTHETIC_SAMPLE.username,
      secret: SYNTHETIC_SAMPLE.defaultTotpSecret,
    });
    const defaultQr = renderQrLuma(defaultUri, { targetEdge: 256, quietModules: 4 });
    assert.equal(await probeTotpQr(defaultQr.luma, defaultQr.width, defaultQr.height), true);

    const randomUri = buildTotpUri({
      issuer: SYNTHETIC_SAMPLE.issuer,
      account: 'rand.synthetic@localhost',
      secret: randomSyntheticBase32(20),
    });
    const randomQr = renderQrLuma(randomUri, { targetEdge: 256, quietModules: 4 });
    assert.equal(await probeTotpQr(randomQr.luma, randomQr.width, randomQr.height), true);

    const decoyQr = renderQrLuma('https://localhost:8787/autofill/', { targetEdge: 256, quietModules: 4 });
    assert.equal(await probeTotpQr(decoyQr.luma, decoyQr.width, decoyQr.height), false);

    const svg = renderQrSvg(defaultUri, { sizePx: 220, quietModules: 4 });
    assert.match(svg, /^<svg\b[^>]*xmlns="http:\/\/www\.w3\.org\/2000\/svg"/);

    // RFC 6238 SHA-1 test vector (secret ASCII "12345678901234567890" at T=59s -> step 1 -> 94287082 / 287082)
    const vec8 = await generateTotp('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ', { timestampMs: 59000, period: 30, digits: 8 });
    assert.equal(vec8.code, '94287082');
    const vec6 = await generateTotp('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ', { timestampMs: 59000, period: 30, digits: 6 });
    assert.equal(vec6.code, '287082');

    const verified = await verifyTotp('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ', '287082', { timestampMs: 59000 });
    assert.equal(verified.valid, true);
    assert.equal(verified.matchedOffset, 0);
  } finally {
    restore();
  }
});
