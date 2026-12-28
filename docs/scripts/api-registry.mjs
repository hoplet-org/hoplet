import fs from 'node:fs';
import path from 'node:path';

/**
 * Reads the REST API straight from the `#[utoipa::path]` handlers in
 * `crates/hoplet-server/src/routes`: method, path, first doc sentence, minimum
 * role (`Auth<Role>`) and whether API tokens are refused.
 */

// Handlers without a doc comment in Rust.
const SUMMARIES = {
  'GET /api/v1/apps': 'List apps',
  'POST /api/v1/apps': 'Create an app',
  'GET /api/v1/apps/{id}': 'Get one app',
  'GET /api/v1/apps/{id}/deployments': "List an app's deployments",
  'GET /api/v1/deployments/{id}': 'Get one deployment',
  'DELETE /api/v1/apps/{id}/env/{key}': 'Delete a variable',
  'GET /api/v1/apps/{id}/domains': "List an app's domains",
  'DELETE /api/v1/apps/{id}/domains/{domain_id}': 'Remove a domain',
  'GET /api/v1/apps/{id}/environment': 'Get whether an app is production or staging',
  'PUT /api/v1/apps/{id}/environment': 'Mark an app as production or staging',
  'GET /api/v1/apps/{id}/previews': "List an app's previews",
  'POST /api/v1/apps/{id}/previews': 'Create or update a preview',
  'DELETE /api/v1/apps/{id}/previews/{name}': 'Delete a preview',
  'POST /api/v1/projects': 'Create a project',
  'GET /api/v1/projects/{id}/spec': 'Get the project as `hoplet.toml`',
  'GET /api/v1/projects/{id}/spec/revisions': 'List past versions',
  'GET /api/v1/projects/{id}/spec/revisions/{rev}': 'Get one past version',
  'POST /api/v1/projects/{id}/spec/plan': 'Preview a change',
  'POST /api/v1/projects/{id}/spec/merge': "Merge your changes with the server's",
  'POST /api/v1/projects/{id}/spec/apply': 'Apply a plan',
  'GET /api/v1/projects/{id}/spec/plans': 'List plans',
  'POST /api/v1/projects/{id}/spec/plans/{pid}/approve': 'Approve a plan',
  'POST /api/v1/projects/{id}/spec/plans/{pid}/approve-and-apply': 'Approve a plan and apply it',
  'POST /api/v1/projects/{id}/spec/plans/{pid}/reject': 'Reject a plan',
  'GET /api/v1/projects/{id}/drift': "Compare the saved project with what's running",
  // Shorter than the Rust doc comment, or without its internals.
  'POST /api/v1/system/snapshot/export': 'Export a server snapshot',
  'GET /api/v1/system/snapshot/restores/{id}': 'Follow the databases and deploys of a restore',
  'POST /api/v1/adopt/preview': 'Preview an adoption without changing anything',
  'POST /api/v1/adopt/execute': 'Adopt a container',
  'GET /api/v1/adopt/containers': 'List containers Hoplet could adopt. Suspected secrets are masked',
  'POST /api/v1/backups/{id}/restore': 'Restore a backup into its live database',
  'POST /api/v1/apps/{id}/deploy/local-image': 'Deploy an image built on your computer',
  'POST /api/v1/apps/{id}/deploy/local-source': 'Build and deploy an uploaded folder',
  'POST /api/v1/apps/{id}/deploy/binary': 'Deploy an uploaded Linux binary',
  'POST /api/v1/github/repos/{owner}/{repo}/clone-token': 'Get a short-lived, read-only token to clone one repository',
  'POST /api/v1/devices/login': 'Pair a device with an email and password',
  'PUT /api/v1/system/dashboard-domain': "Change or clear the dashboard's address",
  'GET /api/v1/media/{id}': 'Get an uploaded logo or avatar. Avatars need a sign-in',
  'POST /api/v1/apps/{id}/wake': 'Wake a sleeping app',
  'POST /api/v1/projects/{id}/secrets/reveal/{*path}': 'Read one vault secret value (recorded in the audit log)',
};

// Served outside the generated OpenAPI document.
const STREAMING = [
  { method: 'GET', route: '/api/v1/events', tag: 'system', role: 'Viewer', summary: 'Follow live server events (server-sent events)' },
  { method: 'POST', route: '/api/v1/system/snapshot/inspect', tag: 'system', role: 'Admin', summary: 'Check a snapshot against this server without changing it' },
  { method: 'POST', route: '/api/v1/system/snapshot/restore', tag: 'system', role: 'Owner', summary: 'Restore a snapshot' },
  { method: 'GET', route: '/api/v1/apps/{id}/terminal', tag: 'apps', role: 'Developer', summary: 'Open a shell in the app (WebSocket)' },
  { method: 'PUT', route: '/api/v1/uploads/blobs/{sha256}', tag: 'uploads', role: 'Developer', summary: 'Upload one file' },
  { method: 'POST', route: '/api/v1/uploads/blobs/batch', tag: 'uploads', role: 'Developer', summary: 'Upload many files at once' },
];

const SECTIONS = [
  ['Machines', ['machines']],
  ['Migrations', ['migrations']],
  ['Sign-in and setup', ['auth']],
  ['Your account', ['account']],
  ['Tokens and devices', ['tokens', 'devices']],
  ['Organization and members', ['organization', 'members', 'audit', 'media']],
  ['Server', ['system']],
  ['Projects', ['projects']],
  ['Apps', ['apps', 'catalog']],
  ['Deployments', ['deployments']],
  ['Variables and domains', ['env', 'domains']],
  ['Databases and backups', ['databases', 'backup storage']],
  ['hoplet.toml, secrets and previews', ['spec', 'secrets', 'previews']],
  ['Local deploys', ['uploads']],
  ['Adopting containers', ['adopt']],
  ['Alerts', ['alerts']],
  ['Plan approvals', ['approvals']],
  ['GitHub and webhooks', ['github', 'webhooks']],
  ['Remote MCP', ['mcp']],
];

function balancedEnd(src, open) {
  let depth = 0;
  let inString = false;
  for (let i = open; i < src.length; i++) {
    const c = src[i];
    if (inString) {
      if (c === '\\') i++;
      else if (c === '"') inString = false;
    } else if (c === '"') inString = true;
    else if (c === '(') depth++;
    else if (c === ')' && --depth === 0) return i;
  }
  throw new Error('Unbalanced #[utoipa::path(...)] attribute');
}

export function parseRustApi(repoRoot) {
  const dir = path.join(repoRoot, 'crates/hoplet-server/src/routes');
  const endpoints = [];
  for (const file of fs.readdirSync(dir).filter((name) => name.endsWith('.rs')).sort()) {
    let src = fs.readFileSync(path.join(dir, file), 'utf8');
    // Migration actions share a Rust handler template. Resolve each invocation
    // before scanning attributes so every literal route and role is documented.
    if (src.includes('macro_rules! action_route')) {
      const template = /macro_rules! action_route \{[\s\S]*?=> \{([\s\S]*?)\n    \};\n\}/.exec(src);
      if (!template) throw new Error('Cannot read migration action template');
      src = src.replace(template[0], '').replace(
        /action_route!\(\s*(\/\/\/[^\n]+)\s*(\w+),\s*("[^"]+"),\s*(\w+),\s*(Action::\w+)\s*\);/g,
        (_, doc, handler, route, role, action) => template[1]
          .replace('$(#[$doc])*', doc).replace('$handler', handler).replace('$path', route)
          .replace('$role', role).replace('$action', action),
      );
      if (src.includes('action_route!(')) throw new Error('Unrecognized migration action');
    }
    const starts = [...src.matchAll(/#\[utoipa::path\(/g)].map((m) => m.index);
    starts.forEach((start, index) => {
      const open = src.indexOf('(', start);
      const end = balancedEnd(src, open);
      const attribute = src.slice(open + 1, end);
      const method = attribute.match(/\b(get|post|put|patch|delete)\b/)[1].toUpperCase();
      const route = attribute.match(/\bpath\s*=\s*"([^"]+)"/)[1];
      const tag = attribute.match(/\btag\s*=\s*"([^"]+)"/)?.[1];
      const next = starts[index + 1] ?? src.length;
      const rest = src.slice(end, next);
      const fnAt = rest.search(/\bfn\s+\w+/);
      const bodyAt = rest.indexOf('{', rest.indexOf(')', fnAt));
      const signature = rest.slice(fnAt, bodyAt);
      const closing = rest.indexOf('\n}\n', bodyAt);
      const body = rest.slice(bodyAt, closing === -1 ? undefined : closing);

      const docs = [];
      for (const line of src.slice(0, start).trimEnd().split('\n').reverse()) {
        const doc = line.match(/^\s*\/\/\/ ?(.*)$/);
        if (!doc) break;
        docs.unshift(doc[1]);
      }
      const sentence = docs.join(' ').replace(/\s+/g, ' ').trim().match(/^.*?[.!?](?=\s|$)/)?.[0] ?? docs.join(' ');
      const key = `${method} ${route}`;
      const summary = SUMMARIES[key] ?? sentence.replace(/\.$/, '');
      if (!summary) throw new Error(`${key} needs a doc comment in ${file} or a line in SUMMARIES`);
      endpoints.push({
        method,
        route,
        tag: tag ?? file.replace('.rs', ''),
        file,
        summary,
        role: signature.includes('Result<Auth<') ? 'Public' : signature.match(/Auth<(?:\w+::)*(\w+)>/)?.[1] ?? 'Public',
        interactive: (tag === "migrations" && body.includes("act(state,")) || /\b(?:require_interactive|interactive_only)\(/.test(body),
      });
    });
  }
  for (const { method, route } of STREAMING) {
    const declared = fs.readdirSync(dir).some((name) => fs.readFileSync(path.join(dir, name), 'utf8').includes(`"${route}"`));
    if (!declared) throw new Error(`${method} ${route} is listed in STREAMING but no longer exists in ${dir}`);
  }
  return [...endpoints.filter((e) => e.tag !== 'internal'), ...STREAMING];
}

export function groupEndpoints(endpoints) {
  const claimed = new Set(SECTIONS.flatMap(([, tags]) => tags));
  const unknown = [...new Set(endpoints.map((e) => e.tag).filter((tag) => !claimed.has(tag)))];
  if (unknown.length > 0) {
    throw new Error(`API tags missing from SECTIONS in docs/scripts/api-registry.mjs: ${unknown.join(', ')}`);
  }
  return SECTIONS.map(([title, tags]) => ({ title, endpoints: endpoints.filter((e) => tags.includes(e.tag)) })).filter(
    (section) => section.endpoints.length > 0,
  );
}

/** Deterministically renders `docs/content/docs/api/endpoints.mdx`. */
export function renderApiReference(endpoints) {
  const lines = [
    '---',
    'title: API endpoints',
    `description: All ${endpoints.length} endpoints, the role each one needs, and which refuse API tokens.`,
    '---',
    '',
    '{/* Generated from crates/hoplet-server/src/routes by `node scripts/sync-api-reference.mjs`. Do not edit by hand. */}',
    '',
    'For request and response fields, use the [OpenAPI file](/docs/api/#get-the-openapi-file).',
    '',
    'Every path starts with `/api/v1`. **Signed in** means the endpoint refuses API tokens. Use a browser session or a paired device.',
  ];
  for (const section of groupEndpoints(endpoints)) {
    lines.push('', `## ${section.title}`, '', '| Endpoint | Role | What it does |', '| --- | --- | --- |');
    for (const e of section.endpoints) {
      const role = e.interactive ? `${e.role}, signed in` : e.role;
      const summary = e.summary.replace(/\|/g, '\\|').replace(/[{}]/g, (c) => `\\${c}`).replace(/`[^`]*`/g, (code) => code.replace(/\\([{}])/g, '$1'));
      lines.push(`| \`${e.method} ${e.route.replace('/api/v1', '')}\` | ${role} | ${summary} |`);
    }
  }
  lines.push('');
  return lines.join('\n');
}
