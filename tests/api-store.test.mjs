import test from 'node:test';
import assert from 'node:assert/strict';
import {
  parseApiStore,
  serializeApiStore,
  historyEntryFor,
  requestFromHistory,
  buildUrl,
  collectionFromLegacy,
  mergeApiStores,
  blankRequest,
} from '../src/lib/apiStore.ts';

/** Semua nilai di `expected` harus ada utuh di `actual` (field tambahan berisi nilai bawaan boleh). */
function assertContains(actual, expected, path = '$') {
  if (Array.isArray(expected)) {
    assert.ok(Array.isArray(actual), `${path} harus array`);
    assert.equal(actual.length, expected.length, `${path}.length`);
    expected.forEach((v, i) => assertContains(actual[i], v, `${path}[${i}]`));
  } else if (expected && typeof expected === 'object') {
    for (const [k, v] of Object.entries(expected)) assertContains(actual?.[k], v, `${path}.${k}`);
  } else {
    assert.deepEqual(actual, expected, path);
  }
}

// Contoh data persis seperti yang ditulis GoShell Windows (ApiStoreData, PascalCase), termasuk field yang tidak dikenal Linux.
const windowsStore = {
  Requests: [
    {
      Id: 'r1',
      Name: 'Login',
      Collection: 'Auth',
      Method: 'POST',
      Url: '{{base_url}}/login',
      Params: [{ Key: 'v', Value: '2', Enabled: true, IsSecret: false, Description: 'versi' }],
      Headers: [{ Key: 'Accept', Value: 'application/json', Enabled: true, IsSecret: false, Description: '' }],
      AuthKind: 'oauth2',
      AuthToken: 'tok',
      OAuthTokenUrl: 'https://idp/token',
      OAuthClientSecret: 'rahasia',
      BodyKind: 'raw',
      BodyText: 'halo',
      Assertions: [{ Kind: 'status', Target: '', Expected: '200', Enabled: true }],
      Extractors: [{ JsonPath: 'data.token', VarName: 'token', Enabled: true }],
      TimeoutSecs: 90,
      ProxyUrl: 'socks5://127.0.0.1:1080',
    },
    { Id: 'r2', Name: 'Form', Collection: 'Auth', Method: 'POST', Url: 'https://x', BodyKind: 'form', FormFields: [{ Key: 'a', Value: '1', Enabled: true }] },
    { Id: 'r3', Name: 'Ping', Collection: 'Umum', Method: 'GET', Url: 'https://y' },
  ],
  Environments: [
    { Id: 'e1', Name: 'Lokal', Variables: [{ Key: 'base_url', Value: 'https://api', Enabled: true, IsSecret: true, Description: 'x' }] },
  ],
  ActiveEnvId: 'e1',
  History: [{ Id: 'h1', TimestampMs: 1700000000000, Method: 'GET', Url: 'https://y', StatusCode: 200, ElapsedMs: 12, Snapshot: { Id: 'r3', Name: 'Ping', Url: 'https://y' } }],
  FutureRootField: { a: 1 },
};

test('format Windows dibaca lalu ditulis ulang tanpa kehilangan field yang tidak dikenal Linux', () => {
  const ui = parseApiStore(JSON.stringify(windowsStore));
  assert.deepEqual(ui.collections.map(c => [c.name, c.requests.length]), [['Auth', 2], ['Umum', 1]]);
  assert.equal(ui.activeEnvId, 'e1');
  const login = ui.collections[0].requests[0];
  assert.equal(login.bodyMode, 'text');
  assert.equal(login.authType, 'oauth2');
  assert.equal(login.params[0].key, 'v');

  const out = JSON.parse(serializeApiStore(ui));
  assertContains(out, windowsStore);
  // Request r1 ditulis lengkap oleh Windows → hasil tulis ulang Linux harus identik.
  assert.deepEqual(out.Requests[0], { ...windowsStore.Requests[0], AuthUser: '', AuthPass: '', ApiKeyName: 'X-API-Key', ApiKeyIn: 'header', GraphqlVars: '' });
});

test('perubahan di Linux ditulis ke format kanonik, termasuk ganti nama koleksi', () => {
  const ui = parseApiStore(JSON.stringify(windowsStore));
  ui.collections[0].name = 'Autentikasi';
  ui.collections[0].requests[0].body = 'baru';
  ui.collections[0].requests[0].bodyMode = 'json';
  const out = JSON.parse(serializeApiStore(ui));
  assert.equal(out.Requests[0].Collection, 'Autentikasi');
  assert.equal(out.Requests[1].Collection, 'Autentikasi');
  assert.equal(out.Requests[0].BodyKind, 'json');
  assert.equal(out.Requests[0].BodyText, 'baru');
  assert.equal(out.Requests[0].OAuthClientSecret, 'rahasia');
  assert.equal(out.Requests[1].BodyKind, 'form');
  assert.ok(!('collections' in out) && !('environments' in out));
});

test('isi kosong / rusak menghasilkan store kosong', () => {
  for (const raw of [null, '', '  ', '{rusak', '[]']) {
    const ui = parseApiStore(raw);
    assert.equal(ui.collections.length, 0);
  }
  const out = JSON.parse(serializeApiStore(parseApiStore('{"Requests":[],"Environments":[],"ActiveEnvId":null,"History":[]}')));
  assert.deepEqual(out, { Requests: [], Environments: [], ActiveEnvId: null, History: [] });
});

test('riwayat membawa Snapshot yang bisa dibuka ulang dengan id baru', () => {
  const ui = parseApiStore(JSON.stringify(windowsStore));
  const req = ui.collections[1].requests[0];
  req.body = 'x'.repeat(9000);
  const h = historyEntryFor(req, 'Umum', 'https://y', 201, 7);
  assert.equal(h._raw.Snapshot.Collection, 'Umum');
  assert.ok(h._raw.Snapshot.BodyText.length < 8300);
  const back = requestFromHistory(h);
  assert.ok(back && back.id !== req.id);
  assert.equal(back.url, 'https://y');
});

test('buildUrl menambahkan Params aktif dan API key di query seperti Windows', () => {
  const ui = parseApiStore(JSON.stringify(windowsStore));
  const req = ui.collections[0].requests[0];
  const resolve = s => s.replace('{{base_url}}', 'https://api');
  assert.equal(buildUrl(req, resolve), 'https://api/login?v=2');
  req.authType = 'apikey';
  req.apiKeyIn = 'query';
  req.apiKeyName = 'key';
  req.authToken = 'a b';
  req.params.push({ key: 'off', value: '1', enabled: false });
  assert.equal(buildUrl(req, resolve), 'https://api/login?v=2&key=a%20b');
});

test('hasil impor Postman (bentuk lama) dilengkapi field model terbaru', () => {
  const col = collectionFromLegacy({ id: 'p', name: 'Postman', requests: [{ id: 'q', name: 'A', method: 'GET', url: 'https://a', headers: [], bodyMode: 'json', body: '{}', authType: 'none' }] });
  assert.deepEqual(col.requests[0].params, []);
  assert.equal(col.requests[0].apiKeyIn, 'header');
});

test('mergeApiStores keeps requests changed on another device while the page was open', () => {
  const store = (requests, extra = {}) =>
    parseApiStore(JSON.stringify({ Requests: requests, Environments: [], ActiveEnvId: '', History: [], ...extra }));
  const req = (Id, Url, Collection = 'Umum') => ({ Id, Name: Id, Method: 'GET', Url, Collection });
  const base = store([req('a', '1'), req('b', '1'), req('c', '1')]);
  const mine = store([req('a', 'sini'), req('b', '1'), req('c', '1')]);
  const theirs = store([req('a', '1'), req('b', 'sana'), req('d', 'baru', 'Lain')], { Baru: 7 });
  const m = mergeApiStores(base, mine, theirs);
  const flat = Object.fromEntries(m.collections.flatMap(c => c.requests.map(r => [r.id, `${c.name}:${r.url}`])));
  assert.deepEqual(flat, { a: 'Umum:sini', b: 'Umum:sana', d: 'Lain:baru' });
  assert.equal(JSON.parse(serializeApiStore(m)).Baru, 7);
});

test('a request already saved here follows later changes from another device', () => {
  const r = { ...blankRequest(), id: 'r1', name: 'A', url: 'https://a' };
  const store = (requests, environments = []) => ({ collections: [{ id: 'c', name: 'Umum', requests }], environments, history: [], activeEnvId: '', rootRaw: {} });
  const mine = store([r], [{ id: 'e1', name: 'Env', vars: [{ key: 'k', value: 'v', enabled: true }] }]);
  const saved = serializeApiStore(mine);
  const remote = JSON.parse(saved);
  remote.Requests[0].Url = 'https://sana';
  remote.Requests[0].Assertions = [{ Kind: 'status' }];
  remote.Environments[0].Variables[0].Value = 'sana';
  const merged = JSON.parse(serializeApiStore(mergeApiStores(parseApiStore(saved), mine, parseApiStore(JSON.stringify(remote)))));
  assert.equal(merged.Requests[0].Url, 'https://sana');
  assert.deepEqual(merged.Requests[0].Assertions, [{ Kind: 'status' }]);
  assert.equal(merged.Environments[0].Variables[0].Value, 'sana');
  const gone = mergeApiStores(parseApiStore(saved), mine, parseApiStore(JSON.stringify({ ...remote, Requests: [], Environments: [] })));
  assert.equal(gone.collections.flatMap(c => c.requests).length, 0);
  assert.equal(gone.environments.length, 0);
  // Diubah di sini setelah disimpan: tetap menang
  const edited = store([{ ...r, url: 'https://sini' }]);
  assert.equal(mergeApiStores(parseApiStore(saved), edited, parseApiStore(JSON.stringify(remote))).collections[0].requests[0].url, 'https://sini');
});
