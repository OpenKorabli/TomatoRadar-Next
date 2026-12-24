import assert from 'node:assert/strict';
import test from 'node:test';

import { loadModule } from './test-loader.mjs';

const qrcode = await loadModule('./qrcode.ts');

function hasFinder(modules, top, left) {
  for (let dr = 0; dr < 7; dr += 1) {
    for (let dc = 0; dc < 7; dc += 1) {
      const expected =
        dr === 0 ||
        dr === 6 ||
        dc === 0 ||
        dc === 6 ||
        (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4);
      assert.equal(
        modules[top + dr][left + dc],
        expected,
        `finder (${top},${left}) mismatch at (${dr},${dc})`,
      );
    }
  }
}

test('encodes short and realistic LAN URLs into valid QR matrices', () => {
  const shortQr = qrcode.encodeQrMatrix('HELLO');
  assert.equal(shortQr.version, 1);
  assert.equal(shortQr.size, 21);
  hasFinder(shortQr.modules, 0, 0);
  hasFinder(shortQr.modules, 0, 14);
  hasFinder(shortQr.modules, 14, 0);
  // Dark module at (4*version + 9, 8)
  assert.equal(shortQr.modules[13][8], true);

  const url = 'http://192.168.100.123:18642/?t=A7K9M2P4';
  const urlQr = qrcode.encodeQrMatrix(url);
  assert.equal(urlQr.version, 3);
  assert.equal(urlQr.size, 29);
  hasFinder(urlQr.modules, 0, 0);
  hasFinder(urlQr.modules, 0, 22);
  hasFinder(urlQr.modules, 22, 0);
  // Alignment pattern center at (22, 22) for version 3
  assert.equal(urlQr.modules[22][22], true);
  assert.equal(urlQr.modules[21][22], false);
  assert.equal(urlQr.modules[20][22], true);
  // Timing patterns
  for (let i = 8; i < urlQr.size - 8; i += 1) {
    assert.equal(urlQr.modules[6][i], i % 2 === 0);
    assert.equal(urlQr.modules[i][6], i % 2 === 0);
  }
  assert.equal(urlQr.modules[8][6], true);

  // Format info copy 1 and copy 2 must agree for every bit 0..14
  for (let i = 0; i < 15; i += 1) {
    const bit1 =
      i < 6
        ? urlQr.modules[i][8]
        : i < 8
          ? urlQr.modules[i + 1][8]
          : i === 8
            ? urlQr.modules[8][7]
            : urlQr.modules[8][14 - i];
    const bit2 =
      i < 8 ? urlQr.modules[8][urlQr.size - 1 - i] : urlQr.modules[urlQr.size - 15 + i][8];
    assert.equal(bit1, bit2, `format bit ${i} mismatch between copies`);
  }
});

test('supports multi-block interleaved versions up to version 8 and builds SVG paths', () => {
  const payloadV8 = 'http://192.168.1.1/' + 'a'.repeat(120);
  const matrix = qrcode.encodeQrMatrix(payloadV8);
  assert.equal(matrix.version, 8);
  assert.equal(matrix.size, 49);
  hasFinder(matrix.modules, 0, 0);
  hasFinder(matrix.modules, 0, 42);
  hasFinder(matrix.modules, 42, 0);

  const svg = qrcode.qrSvgPath('http://192.168.1.10:18642/?t=ABCD1234', 4);
  assert.equal(svg.viewBoxSize, svg.version * 4 + 17 + 8);
  assert.ok(svg.path.startsWith('M4,4h7v1h-7z'));
  assert.throws(() => qrcode.encodeQrMatrix('x'.repeat(200)), /capacity/);
});
