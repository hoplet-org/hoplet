export type ServerEngine = 'auto' | 'podman' | 'docker';
export type ServerAccess = 'ask' | 'domain' | 'tailscale' | 'lan' | 'local';
export type ComputerOs = 'macos' | 'windows' | 'linux';
export type DetectedOs = ComputerOs | 'other';
export type DetectedArch = 'arm64' | 'x64' | 'unknown';

export interface PlatformInfo {
  os: DetectedOs;
  arch: DetectedArch;
}

export interface DownloadAssetSpec {
  id: string;
  name: string;
  label: string;
  os: 'macos' | 'windows' | 'linux';
  osLabel: string;
  arch: 'arm64' | 'x64';
  archLabel: string;
  format: string;
}

export const GITHUB_REPO = 'hoplet-org/hoplet';
export const GITHUB_URL = `https://github.com/${GITHUB_REPO}`;
export const LATEST_RELEASE_API = `https://api.github.com/repos/${GITHUB_REPO}/releases/latest`;
export const RELEASES_URL = `${GITHUB_URL}/releases`;
export const LATEST_DOWNLOAD_BASE = `https://github.com/${GITHUB_REPO}/releases/latest/download`;

export function downloadUrl(assetName: string): string {
  return `${LATEST_DOWNLOAD_BASE}/${assetName}`;
}

export const SHA256SUMS_ASSET = 'SHA256SUMS';
export const SHA256SUMS_URL = downloadUrl(SHA256SUMS_ASSET);

/**
 * The newest prerelease. No stable release exists yet, so every install command and file link is
 * pinned to this tag. Bump this one constant when the next prerelease ships.
 */
export const PRERELEASE_VERSION = '0.0.1-pre.1';
export const PRERELEASE_TAG = `v${PRERELEASE_VERSION}`;
export const PRERELEASE_URL = `${GITHUB_URL}/releases/tag/${PRERELEASE_TAG}`;
const PRERELEASE_DOWNLOAD_BASE = `https://github.com/${GITHUB_REPO}/releases/download/${PRERELEASE_TAG}`;

/** `stable` is GitHub's latest release. `prerelease` is pinned to PRERELEASE_TAG. */
export type ReleaseChannel = 'stable' | 'prerelease';

/** Address of a release file on the chosen channel. */
export function channelFileUrl(name: string, channel: ReleaseChannel): string {
  return channel === 'stable' ? downloadUrl(name) : `${PRERELEASE_DOWNLOAD_BASE}/${name}`;
}

/** Where to read an installer in the browser, at the version the command actually runs. */
export function installerSourceUrl(name: string, channel: ReleaseChannel): string {
  const ref = channel === 'stable' ? 'main' : PRERELEASE_TAG;
  return `${GITHUB_URL}/blob/${ref}/packaging/${name}`;
}

// Installers come from GitHub, never this site, so they outlive a change of domain.
/** Windows and Unix CLI installers. The Windows form sets the version through the environment. */
export function cliInstallCommand(windows: boolean, channel: ReleaseChannel): string {
  if (windows) {
    const env = channel === 'prerelease' ? `$env:HOPLET_VERSION = '${PRERELEASE_VERSION}'; ` : '';
    return `${env}irm ${channelFileUrl('install-cli.ps1', channel)} | iex`;
  }
  const version = channel === 'prerelease' ? ` -s -- --version ${PRERELEASE_VERSION}` : '';
  return `curl -fsSL ${channelFileUrl('install-cli.sh', channel)} | sh${version}`;
}

export const CLI_LOGIN_EXAMPLE = 'hoplet login https://your-server';
export const SETUP_TOKEN_COMMAND =
  'sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet setup-token';

/** Kept for the home page and its install snippets. The download page uses the pinned constants above. */
export const SOURCE_VERSION = PRERELEASE_VERSION;
const SOURCE_BUNDLE = `hoplet-${SOURCE_VERSION}-x86_64-linux`;
export const SOURCE_CLONE_AND_PACKAGE =
  'git clone https://github.com/hoplet-org/hoplet.git && cd hoplet && scripts/package.sh';
export const SOURCE_UPLOAD_BUNDLE =
  `scp dist/${SOURCE_BUNDLE}.tar.gz dist/${SOURCE_BUNDLE}.tar.gz.sha256 you@your-server:`;
export const SOURCE_SERVER_INSTALL =
  `sha256sum -c ${SOURCE_BUNDLE}.tar.gz.sha256 && tar xzf ${SOURCE_BUNDLE}.tar.gz && cd ${SOURCE_BUNDLE} && sudo ./install.sh`;

export function serverArchiveAssets(version: string): { name: string; archLabel: string }[] {
  const clean = version.replace(/^v/, '');
  return [
    { name: `hoplet-${clean}-x86_64-linux.tar.gz`, archLabel: 'Linux x86_64' },
    { name: `hoplet-${clean}-aarch64-linux.tar.gz`, archLabel: 'Linux ARM64' },
  ];
}

export const CLI_ASSETS: readonly DownloadAssetSpec[] = [
  {
    id: 'cli-macos-arm64',
    name: 'hoplet-cli-macos-arm64.tar.gz',
    label: 'macOS (Apple silicon)',
    os: 'macos',
    osLabel: 'macOS',
    arch: 'arm64',
    archLabel: 'Apple silicon',
    format: '.tar.gz',
  },
  {
    id: 'cli-macos-x64',
    name: 'hoplet-cli-macos-x64.tar.gz',
    label: 'macOS (Intel)',
    os: 'macos',
    osLabel: 'macOS',
    arch: 'x64',
    archLabel: 'Intel',
    format: '.tar.gz',
  },
  {
    id: 'cli-linux-x64',
    name: 'hoplet-cli-linux-x64.tar.gz',
    label: 'Linux (x64)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'x64',
    archLabel: 'x64',
    format: '.tar.gz',
  },
  {
    id: 'cli-linux-arm64',
    name: 'hoplet-cli-linux-arm64.tar.gz',
    label: 'Linux (ARM64)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'arm64',
    archLabel: 'ARM64',
    format: '.tar.gz',
  },
  {
    id: 'cli-windows-x64',
    name: 'hoplet-cli-windows-x64.zip',
    label: 'Windows (x64)',
    os: 'windows',
    osLabel: 'Windows',
    arch: 'x64',
    archLabel: 'x64',
    format: '.zip',
  },
  {
    id: 'cli-windows-arm64',
    name: 'hoplet-cli-windows-arm64.zip',
    label: 'Windows (ARM64)',
    os: 'windows',
    osLabel: 'Windows',
    arch: 'arm64',
    archLabel: 'ARM64',
    format: '.zip',
  },
];

export const DESKTOP_ASSETS: readonly DownloadAssetSpec[] = [
  {
    id: 'desktop-macos-arm64',
    name: 'hoplet-desktop-macos-arm64.dmg',
    label: 'macOS (Apple silicon)',
    os: 'macos',
    osLabel: 'macOS',
    arch: 'arm64',
    archLabel: 'Apple silicon',
    format: '.dmg',
  },
  {
    id: 'desktop-macos-x64',
    name: 'hoplet-desktop-macos-x64.dmg',
    label: 'macOS (Intel)',
    os: 'macos',
    osLabel: 'macOS',
    arch: 'x64',
    archLabel: 'Intel',
    format: '.dmg',
  },
  {
    id: 'desktop-windows-x64',
    name: 'hoplet-desktop-windows-x64-setup.exe',
    label: 'Windows (x64)',
    os: 'windows',
    osLabel: 'Windows',
    arch: 'x64',
    archLabel: 'x64',
    format: 'Installer (.exe)',
  },
  {
    id: 'desktop-windows-arm64',
    name: 'hoplet-desktop-windows-arm64-setup.exe',
    label: 'Windows (ARM64)',
    os: 'windows',
    osLabel: 'Windows',
    arch: 'arm64',
    archLabel: 'ARM64',
    format: 'Installer (.exe)',
  },
  {
    id: 'desktop-linux-x64-appimage',
    name: 'hoplet-desktop-linux-x64.AppImage',
    label: 'Linux (x64 AppImage)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'x64',
    archLabel: 'x64',
    format: 'AppImage',
  },
  {
    id: 'desktop-linux-x64-deb',
    name: 'hoplet-desktop-linux-x64.deb',
    label: 'Linux (x64 .deb)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'x64',
    archLabel: 'x64',
    format: '.deb',
  },
  {
    id: 'desktop-linux-x64-rpm',
    name: 'hoplet-desktop-linux-x64.rpm',
    label: 'Linux (x64 .rpm)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'x64',
    archLabel: 'x64',
    format: '.rpm',
  },
  {
    id: 'desktop-linux-arm64-appimage',
    name: 'hoplet-desktop-linux-arm64.AppImage',
    label: 'Linux (ARM64 AppImage)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'arm64',
    archLabel: 'ARM64',
    format: 'AppImage',
  },
  {
    id: 'desktop-linux-arm64-deb',
    name: 'hoplet-desktop-linux-arm64.deb',
    label: 'Linux (ARM64 .deb)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'arm64',
    archLabel: 'ARM64',
    format: '.deb',
  },
  {
    id: 'desktop-linux-arm64-rpm',
    name: 'hoplet-desktop-linux-arm64.rpm',
    label: 'Linux (ARM64 .rpm)',
    os: 'linux',
    osLabel: 'Linux',
    arch: 'arm64',
    archLabel: 'ARM64',
    format: '.rpm',
  },
];

const IPV4_RE = /^\d{1,3}(?:\.\d{1,3}){3}$/;
const HOST_LABEL_RE = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;

export type DomainValidation =
  | { valid: true; hostname: string; error: null }
  | { valid: false; hostname: null; error: string };

/**
 * Validates a dashboard domain before it can be placed into a shell command.
 * Accepts plain ASCII hostnames only (no schemes, paths, spaces, or shell characters).
 */
export function validateDomain(raw: string): DomainValidation {
  const value = raw.trim().toLowerCase();
  if (!value) {
    return { valid: false, hostname: null, error: 'Enter a domain pointing at this server, like hoplet.example.com.' };
  }
  if (value.length > 253) {
    return { valid: false, hostname: null, error: 'Domain must be 253 characters or fewer.' };
  }
  if (!/^[a-z0-9.-]+$/.test(value)) {
    return { valid: false, hostname: null, error: 'Use letters, numbers, hyphens, and dots only.' };
  }
  if (IPV4_RE.test(value)) {
    return { valid: false, hostname: null, error: 'Automatic HTTPS needs a domain name, not an IP address.' };
  }
  const labels = value.split('.');
  if (labels.length < 2) {
    return { valid: false, hostname: null, error: 'Include the full domain name, like hoplet.example.com.' };
  }
  for (const label of labels) {
    if (!HOST_LABEL_RE.test(label)) {
      return { valid: false, hostname: null, error: 'Each part of the domain must start and end with a letter or number.' };
    }
  }
  return { valid: true, hostname: value, error: null };
}

export type InstallMode = 'interactive' | 'unattended';

export interface ServerCommandInput {
  channel: ReleaseChannel;
  /** Interactive asks questions as it runs. Unattended runs with the flags only. */
  mode: InstallMode;
  engine: ServerEngine;
  access: ServerAccess;
  domain: string;
  /** Advanced: API only, no browser dashboard. */
  headless: boolean;
}

export interface ServerCommandResult {
  /** Null until the choices make a safe command. Nothing runnable is shown before that. */
  command: string | null;
  /** What is missing, shown next to the controls. */
  error: string | null;
}

/**
 * Builds the one-line server installer from the real packaging/install.sh flags.
 * Unattended installs have no default access: the installer would otherwise run plain HTTP, public.
 */
export function buildServerInstallCommand({
  channel,
  mode,
  engine,
  access,
  domain,
  headless,
}: ServerCommandInput): ServerCommandResult {
  const flags: string[] = [];
  if (channel === 'prerelease') flags.push('--version', PRERELEASE_VERSION);
  if (engine === 'podman') flags.push('--podman');
  if (engine === 'docker') flags.push('--docker');
  if (headless) flags.push('--headless');

  if (mode === 'unattended') {
    if (access === 'ask') {
      return {
        command: null,
        error: 'Unattended installs need an access choice: domain, Tailscale, LAN, or SSH only.',
      };
    }
    flags.push('--yes');
  }

  if (access === 'domain') {
    const check = validateDomain(domain);
    if (!check.valid) return { command: null, error: check.error };
    flags.push('--domain', check.hostname, '--tls', 'auto');
  } else if (access === 'tailscale') {
    flags.push('--tls', 'tailscale', '--access', 'tailscale');
  } else if (access === 'local') {
    flags.push('--access', 'local');
  } else if (access === 'lan') {
    flags.push('--tls', 'internal', '--access', 'lan');
  }

  const base = `curl -fsSL ${channelFileUrl('install.sh', channel)} | sudo bash`;
  return { command: flags.length ? `${base} -s -- ${flags.join(' ')}` : base, error: null };
}

/**
 * Detects OS and CPU architecture from userAgent and optional Client Hints values.
 * Leaves macOS architecture as 'unknown' when Client Hints are absent (e.g. Safari)
 * so the UI can offer both Apple silicon and Intel instead of guessing.
 */
export function detectPlatform(
  userAgent: string,
  hintPlatform?: string,
  hintArch?: string,
): PlatformInfo {
  const ua = userAgent.toLowerCase();
  const platform = (hintPlatform ?? '').toLowerCase();
  const archHint = (hintArch ?? '').toLowerCase();

  let os: DetectedOs = 'other';
  if (/iphone|ipad|ipod/.test(ua)) {
    os = 'other';
  } else if (/android/.test(ua)) {
    os = 'other';
  } else if (platform.includes('mac') || /macintosh|mac os x/.test(ua)) {
    os = 'macos';
  } else if (platform.includes('win') || /windows/.test(ua)) {
    os = 'windows';
  } else if (platform.includes('linux') || /linux|x11|cros/.test(ua)) {
    os = 'linux';
  }

  let arch: DetectedArch = 'unknown';
  if (archHint) {
    if (archHint === 'arm' || archHint === 'arm64' || archHint === 'aarch64') {
      arch = 'arm64';
    } else if (archHint === 'x86' || archHint === 'x86_64' || archHint === 'amd64') {
      arch = 'x64';
    }
  } else if (os === 'linux') {
    if (/aarch64|arm64/.test(ua)) arch = 'arm64';
    else if (/x86_64|amd64|x64/.test(ua)) arch = 'x64';
  } else if (os === 'windows') {
    if (/arm64|aarch64/.test(ua)) arch = 'arm64';
    else if (/win64|wow64|x64|x86_64|amd64/.test(ua)) arch = 'x64';
  }
  // On macOS without Client Hints (Safari / Firefox), intentionally keep arch = 'unknown'.

  return { os, arch };
}

/**
 * Reads the Mac chip from a WebGL renderer string, for browsers without Client Hints.
 * Firefox names the GPU. Safari says "Apple GPU" on every Mac, which tells us nothing.
 */
export function macArchFromGpu(renderer: string): DetectedArch {
  if (/apple m\d/i.test(renderer)) return 'arm64';
  if (/intel|radeon|amd|nvidia|geforce/i.test(renderer)) return 'x64';
  return 'unknown';
}

/** Formats asset byte sizes with consistent decimal units. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '';
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(0)} KB`;
  const mb = kb / 1024;
  if (mb < 100) return `${mb.toFixed(1)} MB`;
  return `${mb.toFixed(0)} MB`;
}

/** Desktop files for a platform, best choice first. An unknown chip returns both. */
export function desktopAssetsFor(os: ComputerOs, arch: DetectedArch): DownloadAssetSpec[] {
  return DESKTOP_ASSETS.filter((a) => a.os === os && (arch === 'unknown' || a.arch === arch));
}

export function cliAssetsFor(os: ComputerOs, arch: DetectedArch): DownloadAssetSpec[] {
  return CLI_ASSETS.filter((a) => a.os === os && (arch === 'unknown' || a.arch === arch));
}
