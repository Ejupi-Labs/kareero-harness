import { createHash, randomUUID, timingSafeEqual } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { createServer } from 'node:https';

// Independent receiver for the native broker test. The browser package uses its own fixture.
const generated = spawnSync('pwsh', ['-NoProfile', '-NonInteractive', '-Command',
  '$ErrorActionPreference = "Stop"\n'
  + '$key = [System.Security.Cryptography.RSA]::Create(2048)\n'
  + '$request = [System.Security.Cryptography.X509Certificates.CertificateRequest]::new("CN=careers.example.test", $key, [System.Security.Cryptography.HashAlgorithmName]::SHA256, [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)\n'
  + '$names = [System.Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()\n'
  + '$names.AddDnsName("careers.example.test")\n'
  + '$request.CertificateExtensions.Add($names.Build())\n'
  + '$request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension]::new($true, $false, 0, $true))\n'
  + '$now = [DateTimeOffset]::UtcNow\n'
  + '$cert = $request.CreateSelfSigned($now.AddMinutes(-1), $now.AddMinutes(15))\n'
  + '@{ key = $key.ExportPkcs8PrivateKeyPem(); cert = $cert.ExportCertificatePem() } | ConvertTo-Json -Compress'
], { encoding: 'utf8', timeout: 15_000, windowsHide: true });
if (generated.status !== 0) process.exit(1);
const tls = JSON.parse(generated.stdout);
let origin;
let account;
let digest;
const counts = { registrations: 0, signIns: 0 };

const hash = value => createHash('sha256').update(value, 'utf8').digest();
function sameBytes(left, right) { return timingSafeEqual(left, right); }

async function readOperation(request) {
  const buffers = [];
  let size = 0;
  try {
    for await (const chunk of request) {
      buffers.push(chunk);
      size += chunk.length;
      if (size > 4096) throw new Error('body_size');
    }
    const combined = Buffer.concat(buffers);
    try {
      return JSON.parse(combined.toString('utf8'));
    } finally { combined.fill(0); }
  } finally { for (const chunk of buffers) chunk.fill(0); }
}

const server = createServer(tls, async (request, response) => {
  const send = (status, data) => response.writeHead(status, {
    'content-type': 'application/json', 'cache-control': 'no-store',
  }).end(JSON.stringify(data));
  if (request.headers.host !== new URL(origin).host) return send(421, {});
  if (request.method === 'GET') {
    if (request.url === '/fixture-counts') return send(200, counts);
    if (request.url === '/registration-receipt' && account) return send(200, account);
    return send(404, {});
  }
  if (request.method !== 'POST' || request.headers.origin !== origin
      || request.headers['content-type'] !== 'application/json') return send(403, {});
  try {
    const body = await readOperation(request);
    if (typeof body.password !== 'string' || body.password.length !== 26
        || body.account !== 'Candidate' || body.realm !== 'north') return send(422, {});
    if (request.url === '/register') {
      counts.registrations++;
      if (account) return send(409, {});
      account = { account: body.account, realm: body.realm, attemptRef: body.attemptRef, evidenceRef: randomUUID() };
      digest = hash(body.password);
      request.socket.destroy();
      return;
    }
    if (request.url === '/sign-in') {
      counts.signIns++;
      const received = hash(body.password);
      const accepted = account && sameBytes(received, digest);
      received.fill(0);
      return send(accepted ? 200 : 403, {});
    }
    return send(404, {});
  } catch {
    return send(422, {});
  }
});

server.listen(0, '127.0.0.1', () => {
  const { port } = server.address();
  origin = 'https://careers.example.test:' + port;
  // Share only the public certificate and the ephemeral listener's port.
  console.log(JSON.stringify({ port, certificate: tls.cert }));
});
process.stdin.resume();
process.stdin.on('end', () => server.close(() => {
  if (digest) digest.fill(0);
  process.exit(0);
}));
