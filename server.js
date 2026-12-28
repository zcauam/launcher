const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');

const PORT = Number(process.env.PORT || 3000);
const API_SECRET = process.env.API_SECRET || 'troque-este-segredo';
const LICENSE_RE = /^license:[a-f0-9]{32}$/i;
const players = new Map();
let order = [];

const publicDir = path.join(__dirname, 'public');
function json(res, status, body) {
  res.writeHead(status, { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store', 'access-control-allow-origin': '*' });
  res.end(JSON.stringify(body));
}
function readBody(req) {
  return new Promise((resolve, reject) => {
    let data = '';
    req.on('data', chunk => { data += chunk; if (data.length > 8192) reject(new Error('Body muito grande')); });
    req.on('end', () => { try { resolve(JSON.parse(data || '{}')); } catch { reject(new Error('JSON inválido')); } });
    req.on('error', reject);
  });
}
function position(id) { const i = order.indexOf(id); return i < 0 ? null : i + 1; }
function snapshot(id) {
  const p = players.get(id);
  if (!p) return { status: 'not_queued', position: null, queueSize: order.length };
  return { status: p.status, position: position(id), queueSize: order.length, expiresAt: p.expiresAt || null };
}
function emitSnapshot(res, id) { json(res, 200, snapshot(id)); }
const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, `http://${req.headers.host || 'localhost'}`);
  if (req.method === 'OPTIONS') { res.writeHead(204, { 'access-control-allow-origin': '*', 'access-control-allow-methods': 'GET,POST,DELETE,OPTIONS', 'access-control-allow-headers': 'content-type,x-api-secret' }); return res.end(); }
  try {
    if (url.pathname === '/api/queue' && req.method === 'POST') {
      const { license } = await readBody(req);
      if (!LICENSE_RE.test(license || '')) return json(res, 400, { error: 'Informe uma licença FiveM válida (license: + 32 caracteres hexadecimais).' });
      const id = license.toLowerCase();
      let p = players.get(id);
      if (!p || p.status === 'expired' || p.status === 'used') {
        p = { status: 'waiting', createdAt: Date.now(), expiresAt: null, ticket: null };
        players.set(id, p); order.push(id);
        promoteNext();
      }
      return emitSnapshot(res, id);
    }
    if (url.pathname.startsWith('/api/queue/') && req.method === 'GET') {
      const id = decodeURIComponent(url.pathname.slice('/api/queue/'.length)).toLowerCase();
      return emitSnapshot(res, id);
    }
    if (url.pathname.startsWith('/api/queue/') && req.method === 'DELETE') {
      const id = decodeURIComponent(url.pathname.slice('/api/queue/'.length)).toLowerCase();
      players.delete(id); order = order.filter(x => x !== id); promoteNext();
      return json(res, 200, { status: 'cancelled', position: null, queueSize: order.length });
    }
    if (url.pathname === '/api/authorize' && req.method === 'POST') {
      if (!safeEqual(req.headers['x-api-secret'] || '', API_SECRET)) return json(res, 401, { error: 'Não autorizado' });
      const { license } = await readBody(req);
      const p = players.get((license || '').toLowerCase());
      if (!p || p.status !== 'ready' || p.expiresAt <= Date.now()) return json(res, 403, { allowed: false });
      p.status = 'used'; p.ticket = crypto.randomBytes(24).toString('hex');
      order = order.filter(x => x !== license.toLowerCase()); promoteNext();
      return json(res, 200, { allowed: true, ticket: p.ticket });
    }
    if (url.pathname === '/api/health') return json(res, 200, { ok: true });
    if (req.method === 'GET') {
      const file = url.pathname === '/' ? 'index.html' : path.normalize(url.pathname).replace(/^([.][.][/\\])+/, '').replace(/^[/\\]/, '');
      const full = path.join(publicDir, file);
      if (full.startsWith(publicDir) && fs.existsSync(full) && fs.statSync(full).isFile()) {
        const ext = path.extname(full);
        res.writeHead(200, { 'content-type': ext === '.css' ? 'text/css; charset=utf-8' : ext === '.js' ? 'text/javascript; charset=utf-8' : 'text/html; charset=utf-8' });
        return fs.createReadStream(full).pipe(res);
      }
    }
    json(res, 404, { error: 'Não encontrado' });
  } catch (err) { json(res, 400, { error: err.message || 'Falha na requisição' }); }
});

function safeEqual(a, b) {
  const x = Buffer.from(a), y = Buffer.from(b);
  return x.length === y.length && crypto.timingSafeEqual(x, y);
}
function promoteNext() {
  while (order.length) {
    const id = order[0], p = players.get(id);
    if (!p || p.status !== 'waiting') { order.shift(); continue; }
    p.status = 'ready'; p.expiresAt = Date.now() + 5 * 60 * 1000;
    const expiry = p.expiresAt;
    setTimeout(() => {
      if (p.status === 'ready' && p.expiresAt === expiry) { p.status = 'expired'; order = order.filter(x => x !== id); promoteNext(); }
    }, 5 * 60 * 1000).unref();
    break;
  }
}
server.listen(PORT, () => console.log(`Launcher de fila disponível em http://localhost:${PORT}`));
