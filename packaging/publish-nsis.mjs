import { createHash, createPublicKey, verify } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { devNull } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const ROOT = fileURLToPath(new URL('../', import.meta.url));
const PREFIX = 'openkorabli/tomatoradar/';
const DOWNLOAD_BASE = `https://dl.vulpestela.dev/${PREFIX}`;
const METADATA_API = `https://api.github.com/repos/OpenKorabli/metadata/contents/${PREFIX}latest.json`;

function check(ok, message) {
  if (!ok) {
    throw new Error(message);
  }
}

function sha256Hex(bytes) {
  return createHash('sha256').update(bytes).digest('hex');
}

function decodeBase64(text) {
  const raw = Buffer.from(text, 'base64');
  check(raw.length > 0 && raw.toString('base64') === text, 'Invalid base64 data');
  return raw;
}

function parsePublicKey(text) {
  const lines = decodeBase64(text).toString('utf8').trim().split(/\r?\n/);
  check(lines.length === 2, 'Expected a Tauri public key');
  const key = decodeBase64(lines[1]);
  check(key.length === 42 && key.toString('ascii', 0, 2) === 'Ed', 'Invalid public key');
  return key;
}

/**
 * Verifies the installer binary, minisign packet, public key, and latest.json manifest.
 */
export function verifyRelease({ version, installer, signature, pubkey, manifest }) {
  check(/^[1-9]\d\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version), 'Expected a stable YY.minor.patch release');
  check(installer.subarray(0, 2).toString('ascii') === 'MZ', 'Expected a Windows installer');
  const key = parsePublicKey(pubkey.trim());
  const trimmedSig = signature.trim();
  const lines = decodeBase64(trimmedSig).toString('utf8').trim().split(/\r?\n/);
  check(lines.length === 4 && lines[2].startsWith('trusted comment: '), 'Invalid Tauri signature packet');

  const packet = decodeBase64(lines[1]);
  const algorithm = packet.toString('ascii', 0, 2);
  check(packet.length === 74 && ['Ed', 'ED'].includes(algorithm), 'Unsupported signature algorithm');
  check(packet.subarray(2, 10).equals(key.subarray(2, 10)), 'Wrong signing key');

  const publicKey = createPublicKey({
    key: { kty: 'OKP', crv: 'Ed25519', x: key.subarray(10).toString('base64url') },
    format: 'jwk',
  });
  const payload = algorithm === 'ED' ? createHash('blake2b512').update(installer).digest() : installer;
  const sig = packet.subarray(10);
  check(verify(null, payload, publicKey, sig), 'Installer signature mismatch');

  const comment = lines[2].slice('trusted comment: '.length);
  check(
    verify(null, Buffer.concat([sig, Buffer.from(comment)]), publicKey, decodeBase64(lines[3])),
    'Signed comment mismatch',
  );
  const versions = comment.split('\t').filter((entry) => entry.startsWith('version:'));
  check(versions.length === 1 && versions[0] === `version:${version}`, 'Signed version mismatch');

  const relativePath = `releases/${version}/TomatoRadar_${version}_x64-setup.exe`;
  const expectedUrl = `${DOWNLOAD_BASE}${relativePath}`;
  check(manifest && typeof manifest === 'object', 'Missing release manifest');
  check(manifest.version === version, `Manifest version mismatch (${manifest.version} != ${version})`);
  const target = manifest.platforms?.['windows-x86_64'];
  check(target && typeof target === 'object', 'Manifest missing windows-x86_64 target');
  check(target.url === expectedUrl, `Manifest URL mismatch (${target.url} != ${expectedUrl})`);
  check(target.signature === trimmedSig, 'Manifest signature mismatch');

  return { path: relativePath, manifest, installer };
}

/**
 * Resolves and validates the target Cloudflare R2 S3-compatible upload URL.
 */
export function resolveR2UploadUrl({ accountId = '', endpoint = '', bucket = 'vulpe', path }) {
  const cleanBucket = (bucket || 'vulpe').trim();
  check(/^[a-z0-9-]{3,63}$/.test(cleanBucket), 'Invalid R2 bucket');
  check(typeof path === 'string' && path.length > 0 && !path.startsWith('/'), 'Invalid R2 object path');

  let base = '';
  const cleanEndpoint = endpoint.trim();
  if (cleanEndpoint) {
    let parsed;
    try {
      parsed = new URL(cleanEndpoint);
    } catch {
      throw new Error('Invalid R2 endpoint URL');
    }
    check(
      parsed.protocol === 'https:' &&
        parsed.hostname.endsWith('.r2.cloudflarestorage.com') &&
        !parsed.username &&
        !parsed.password &&
        !parsed.search &&
        !parsed.hash,
      'Invalid R2 endpoint URL',
    );
    base = parsed.origin;
  } else {
    const cleanAccount = accountId.trim();
    check(/^[a-f0-9]{32}$/i.test(cleanAccount), 'Invalid or missing R2 account id');
    base = `https://${cleanAccount}.r2.cloudflarestorage.com`;
  }

  return `${base}/${cleanBucket}/${PREFIX}${path}`;
}

export function validateR2Config(env = process.env, path = 'releases/check/file.exe') {
  const id = (env.R2_ACCESS_KEY_ID || env.R2_ACCESS_KEY || '').trim();
  const key = (env.R2_SECRET_ACCESS_KEY || env.R2_SECRET_KEY || '').trim();
  check(/^[A-Za-z0-9]+$/.test(id), 'Missing or invalid R2 access key id');
  check(/^[A-Za-z0-9+/=]+$/.test(key), 'Missing or invalid R2 secret access key');
  const uploadUrl = resolveR2UploadUrl({
    accountId: env.R2_ACCOUNT_ID || '',
    endpoint: env.R2_ENDPOINT || '',
    bucket: env.R2_BUCKET || 'vulpe',
    path,
  });
  return { id, key, uploadUrl };
}

export function uploadToR2({ path, file, installer }, env = process.env) {
  const { id, key, uploadUrl } = validateR2Config(env, path);
  const result = spawnSync(
    process.platform === 'win32' ? 'curl.exe' : 'curl',
    [
      '--disable',
      '--config',
      '-',
      '--aws-sigv4',
      'aws:amz:auto:s3',
      '--silent',
      '--show-error',
      '--max-time',
      '300',
      '--output',
      devNull,
      '--write-out',
      '%{http_code}',
      '--header',
      'If-None-Match: *',
      '--header',
      `x-amz-content-sha256: ${sha256Hex(installer)}`,
      '--header',
      'Content-Type: application/octet-stream',
      '--header',
      'Cache-Control: public, max-age=31536000, immutable',
      '--upload-file',
      file,
      uploadUrl,
    ],
    { input: `user = "${id}:${key}"\n`, encoding: 'utf8' },
  );
  check(
    result.status === 0 && ['200', '201', '412'].includes(result.stdout),
    `R2 upload failed (exit ${result.status}, HTTP ${result.stdout || 'none'}): ${(result.stderr || '').trim()}`,
  );
  return result.stdout;
}

/**
 * Publishes an already-verified release to R2 and OpenKorabli/metadata.
 */
export async function publishRelease(
  release,
  {
    token = process.env.METADATA_TOKEN,
    dryRun = false,
    request = fetch,
    putObject = uploadToR2,
    validateR2 = () => validateR2Config(process.env, release.path),
  } = {},
) {
  check(token && token.trim().length > 0, 'Missing METADATA_TOKEN');
  const { manifest, installer } = release;
  const { version } = manifest;
  const target = manifest.platforms['windows-x86_64'];
  const api = (opts = {}) => ({
    redirect: 'error',
    signal: AbortSignal.timeout(30_000),
    headers: {
      Authorization: `Bearer ${token.trim()}`,
      Accept: 'application/vnd.github+json',
      'Content-Type': 'application/json',
    },
    ...opts,
  });

  const current = await request(`${METADATA_API}?ref=main`, api());
  check(current.status === 404 || current.status === 200, `Cannot read metadata, HTTP ${current.status}`);

  let sha;
  let same = false;
  if (current.status === 200) {
    const data = await current.json();
    sha = data.sha;
    const previous = JSON.parse(Buffer.from(data.content, 'base64').toString('utf8'));
    check(sha && /^[1-9]\d\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(previous.version), 'Unexpected current manifest');
    const oldParts = previous.version.split('.').map(Number);
    const delta = version
      .split('.')
      .map((part, index) => Number(part) - oldParts[index])
      .find((diff) => diff !== 0);
    check(delta === undefined || delta > 0, `Refusing a downgrade (${previous.version} -> ${version})`);
    same = delta === undefined;
    const existing = previous.platforms?.['windows-x86_64'];
    check(
      !same || (existing?.url === target.url && existing?.signature === target.signature),
      'Conflicting release for same version',
    );
  }

  if (dryRun) {
    validateR2();
    return same
      ? `Dry run OK: v${version} is already published`
      : `Dry run OK: ready to publish v${version}`;
  }

  if (!same) {
    await putObject(release);
  }

  const download = await request(target.url, {
    redirect: 'error',
    signal: AbortSignal.timeout(300_000),
  });
  check(download.status === 200, `Public download failed, HTTP ${download.status}`);
  const digest = createHash('sha256');
  let size = 0;
  for await (const chunk of download.body) {
    size += chunk.length;
    check(size <= installer.length, 'Public download size mismatch');
    digest.update(chunk);
  }
  check(size === installer.length && digest.digest('hex') === sha256Hex(installer), 'Public SHA-256 mismatch');

  if (same) {
    return `Already published v${version}`;
  }

  const content = Buffer.from(JSON.stringify(manifest, null, 2) + '\n').toString('base64');
  const result = await request(
    METADATA_API,
    api({
      method: 'PUT',
      body: JSON.stringify({
        branch: 'main',
        message: `chore(tomatoradar): publish v${version}`,
        sha,
        content,
      }),
    }),
  );
  check([200, 201].includes(result.status), `Metadata write failed, HTTP ${result.status}`);
  return `Published v${version} to OpenKorabli/metadata`;
}

function parseArgs(argv) {
  let dir = '';
  let pubkeyArg = '';
  let dryRun = false;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--dir') {
      dir = argv[i + 1] ?? '';
      i += 1;
    } else if (arg === '--pubkey') {
      pubkeyArg = argv[i + 1] ?? '';
      i += 1;
    } else if (arg === '--dry-run') {
      dryRun = true;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  check(dir.trim().length > 0, 'Usage: node packaging/publish-nsis.mjs --dir <artifact-dir> [--dry-run]');
  return { dir: resolve(dir), pubkeyArg, dryRun };
}

async function main(argv) {
  const { dir, pubkeyArg, dryRun } = parseArgs(argv);
  const config = JSON.parse(readFileSync(join(ROOT, 'src-tauri', 'tauri.conf.json'), 'utf8'));
  const version = config.version;

  let pubkey = (pubkeyArg || process.env.TAURI_SIGNING_PUBLIC_KEY || '').trim();
  if (pubkey && existsSync(pubkey)) {
    pubkey = readFileSync(pubkey, 'utf8').trim();
  }
  check(pubkey.length > 0, 'Missing TAURI_SIGNING_PUBLIC_KEY');

  const installerFile = join(dir, `TomatoRadar_${version}_x64-setup.exe`);
  const signatureFile = `${installerFile}.sig`;
  const manifestFile = join(dir, 'latest.json');

  const installer = readFileSync(installerFile);
  const signature = readFileSync(signatureFile, 'utf8').trim();
  const manifest = JSON.parse(readFileSync(manifestFile, 'utf8'));

  const release = verifyRelease({ version, installer, signature, pubkey, manifest });
  const message = await publishRelease({ ...release, file: installerFile }, { dryRun });
  console.log(message);
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
