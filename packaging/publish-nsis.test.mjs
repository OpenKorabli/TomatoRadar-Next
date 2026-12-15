import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { publishRelease, resolveR2UploadUrl, verifyRelease } from './publish-nsis.mjs';

const installer = Buffer.from('MZ synthetic NSIS installer payload');
const version = '26.1.0';
const url = `https://dl.vulpestela.dev/openkorabli/tomatoradar/releases/${version}/TomatoRadar_${version}_x64-setup.exe`;
const api = 'https://api.github.com/repos/OpenKorabli/metadata/contents/openkorabli/tomatoradar/latest.json';

function b64(data) {
  return Buffer.from(data).toString('base64');
}

function fixture(algo, targetVersion = version) {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const keyId = randomBytes(8);
  const rawPub = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
  const pubkey = b64(`untrusted comment: test\n${b64(Buffer.concat([Buffer.from('Ed'), keyId, rawPub]))}`);
  const comment = `timestamp:1\tfile:TomatoRadar_${targetVersion}_x64-setup.exe\tversion:${targetVersion}`;
  const payloadHash = algo === 'ED' ? createHash('blake2b512').update(installer).digest() : installer;
  const sig = sign(null, payloadHash, privateKey);
  const packet = b64(Buffer.concat([Buffer.from(algo), keyId, sig]));
  const globalSig = sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey);
  const signature = b64(['untrusted comment: fixture', packet, `trusted comment: ${comment}`, b64(globalSig)].join('\n'));
  const manifest = {
    version: targetVersion,
    notes: 'Test release',
    pub_date: '2026-12-15T15:00:00.000Z',
    platforms: { 'windows-x86_64': { url: url.replaceAll(version, targetVersion), signature } },
  };
  return { pubkey, signature, manifest };
}

for (const algo of ['Ed', 'ED']) {
  test(`${algo}: verifyRelease accepts valid packets and rejects tampering`, () => {
    const { pubkey, signature, manifest } = fixture(algo);
    const verified = verifyRelease({ version, installer, signature, pubkey, manifest });
    assert.equal(verified.path, `releases/${version}/TomatoRadar_${version}_x64-setup.exe`);

    assert.throws(
      () => verifyRelease({ version: '26.2.0', installer, signature, pubkey, manifest }),
      /Signed version mismatch/,
    );
    assert.throws(
      () => verifyRelease({ version, installer: Buffer.from('MZ altered'), signature, pubkey, manifest }),
      /signature mismatch/,
    );
    assert.throws(
      () => verifyRelease({ version, installer, signature, pubkey: fixture(algo).pubkey, manifest }),
      /Wrong signing key/,
    );

    const forged = b64(Buffer.from(signature, 'base64').toString('utf8').replace(`version:${version}`, 'version:27.0.0'));
    assert.throws(
      () => verifyRelease({ version: '27.0.0', installer, signature: forged, pubkey, manifest: { ...manifest, version: '27.0.0' } }),
      /comment mismatch/,
    );
    assert.throws(
      () =>
        verifyRelease({
          version,
          installer,
          signature,
          pubkey,
          manifest: { ...manifest, platforms: { 'windows-x86_64': { url: 'https://evil.example/a.exe', signature } } },
        }),
      /Manifest URL mismatch/,
    );
  });
}

test('resolveR2UploadUrl validates accountId, endpoint, and bucket', () => {
  assert.equal(
    resolveR2UploadUrl({
      accountId: '0123456789abcdef0123456789abcdef',
      path: 'releases/26.0.0/TomatoRadar_26.0.0_x64-setup.exe',
    }),
    'https://0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com/vulpe/openkorabli/tomatoradar/releases/26.0.0/TomatoRadar_26.0.0_x64-setup.exe',
  );
  assert.equal(
    resolveR2UploadUrl({
      endpoint: 'https://0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com/',
      bucket: 'custom-bucket',
      path: 'releases/26.0.0/TomatoRadar_26.0.0_x64-setup.exe',
    }),
    'https://0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com/custom-bucket/openkorabli/tomatoradar/releases/26.0.0/TomatoRadar_26.0.0_x64-setup.exe',
  );
  assert.throws(() => resolveR2UploadUrl({ accountId: 'bad', path: 'x' }), /account id/);
  assert.throws(
    () => resolveR2UploadUrl({ endpoint: 'https://evil.example.com', path: 'x' }),
    /endpoint URL/,
  );
});

function simulate({ previous, bytes = installer, status = 201, dryRun = false } = {}) {
  const events = [];
  const manifest = {
    version,
    notes: '',
    pub_date: '2026-12-15T15:00:00.000Z',
    platforms: { 'windows-x86_64': { url, signature: 'sig' } },
  };
  const task = publishRelease(
    { path: `releases/${version}/TomatoRadar_${version}_x64-setup.exe`, manifest, installer },
    {
      token: 'mock-token',
      dryRun,
      validateR2() {
        events.push('validate-r2');
      },
      putObject() {
        events.push('upload');
      },
      async request(path, opts) {
        assert.equal(opts.redirect, 'error');
        if (path === url) {
          events.push('verify');
          assert.equal(opts.headers, undefined);
          return new Response(bytes);
        }
        assert.equal(opts.headers.Authorization, 'Bearer mock-token');
        if (opts.method === 'PUT') {
          events.push('commit');
          assert.equal(path, api);
          const body = JSON.parse(opts.body);
          assert.equal(body.sha, previous ? 'latest-blob' : undefined);
          assert.equal(body.branch, 'main');
          assert.deepEqual(JSON.parse(Buffer.from(body.content, 'base64').toString('utf8')), manifest);
          return new Response(null, { status });
        }
        assert.equal(path, `${api}?ref=main`);
        events.push('read');
        return previous
          ? Response.json({
              sha: 'latest-blob',
              content: Buffer.from(JSON.stringify(previous)).toString('base64'),
            })
          : new Response(null, { status: 404 });
      },
    },
  );
  return { events, task, manifest };
}

test('first publish and version advance verify public SHA-256 before committing', async () => {
  for (const previous of [undefined, { version: '26.0.0', platforms: { 'windows-x86_64': { url, signature: 'old' } } }]) {
    const { events, task } = simulate({ previous });
    const msg = await task;
    assert.match(msg, /Published/);
    assert.deepEqual(events, ['read', 'upload', 'verify', 'commit']);
  }
});

test('idempotent retry skips upload and metadata commit', async () => {
  const { events, task } = simulate({
    previous: { version, platforms: { 'windows-x86_64': { url, signature: 'sig' } } },
  });
  const msg = await task;
  assert.match(msg, /Already published/);
  assert.deepEqual(events, ['read', 'verify']);
});

test('dryRun validates metadata and R2 config without uploading or committing', async () => {
  const { events, task } = simulate({ dryRun: true });
  const msg = await task;
  assert.match(msg, /Dry run OK/);
  assert.deepEqual(events, ['read', 'validate-r2']);
});

test('public SHA-256 mismatch aborts before metadata commit', async () => {
  const { events, task } = simulate({ bytes: Buffer.from('MZ altered') });
  await assert.rejects(task, /SHA-256/);
  assert.deepEqual(events, ['read', 'upload', 'verify']);
});

test('downgrade and conflicting same-version signature stop before upload', async () => {
  for (const previous of [
    { version: '27.0.0', platforms: { 'windows-x86_64': { url, signature: 'sig' } } },
    { version, platforms: { 'windows-x86_64': { url, signature: 'different' } } },
  ]) {
    const { events, task } = simulate({ previous });
    await assert.rejects(task, /downgrade|Conflicting/);
    assert.deepEqual(events, ['read']);
  }
});

test('concurrent 409 conflict surfaces error', async () => {
  const { events, task } = simulate({
    previous: { version: '26.0.0', platforms: { 'windows-x86_64': { url, signature: 'old' } } },
    status: 409,
  });
  await assert.rejects(task, /HTTP 409/);
  assert.deepEqual(events, ['read', 'upload', 'verify', 'commit']);
});
