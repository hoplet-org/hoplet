export type ServerHealth =
  | 'connecting'
  | 'online'
  | 'deploying'
  | 'degraded'
  | 'offline'
  | 'unauthorized'
  | 'tls_mismatch'
import type { McpScopePolicy } from '../../../../packages/ui/src/lib/mcp-policy.ts'

export type ServerMode = 'full' | 'headless'
export type AccessMode = 'public' | 'lan' | 'tailscale' | 'local'
export type Access = AccessMode
export type TlsMode = 'auto' | 'internal' | 'tailscale' | 'off'
export type Role = 'viewer' | 'developer' | 'admin' | 'owner'
export type TokenKind = 'api' | 'device' | 'oauth'
export type SourceKind = 'image' | 'git' | 'local'
export type BuildType = 'auto' | 'dockerfile' | 'railpack' | 'spa' | 'compose'
export type DatabaseEngine = 'postgres' | 'mysql' | 'mariadb' | 'redis' | 'mongodb'
export type AlertEvent = 'deploy_failed' | 'app_crashed' | 'app_down' | 'disk_low' | 'backup_failed'

export interface ServerMeta {
  server_version: string
  api_version: number
  mode?: ServerMode
  access?: AccessMode
  capabilities: string[]
  sealed_box_public_key?: string | null
  arch?: string | null
}

export interface SystemInfo {
  version: string
  engine?: string | null
  engine_version?: string | null
  proxy_ready: boolean
  proxy_sync_ok?: boolean | null
  proxy_sync_error?: string | null
  proxy_sync_at?: string | null
  cpu_percent: number
  memory_used: number
  memory_total: number
  disk_used: number
  disk_total: number
  apps_running: number
  apps_total: number
}

export interface User {
  id: string
  email: string
  name: string
  avatar_url?: string | null
}

export interface Organization {
  id: string
  name: string
  slug: string
  logo_url?: string | null
  accent_color: string
  env_label?: string | null
  env_color?: string | null
}

export interface Me {
  user: User
  org: Organization
  role: Role
  csrf_token: string
  must_change_password: boolean
}

export interface Project {
  id: string
  name: string
  slug: string
  description: string
  app_count: number
  spec_revision?: number | null
  created_at: string
}

export interface AppCrash {
  at: string
  reason: string
  restarts: number
}

export type ServiceKind = 'server' | 'static'

export interface StaticRedirect {
  from: string
  to: string
  status: number
}

export interface StaticSiteSpec {
  output: string
  spa: boolean
  headers?: Record<string, Record<string, string>>
  redirects?: StaticRedirect[]
}

export interface RuntimeOptionsSpec {
  shm_size_bytes?: number | null
  ulimits?: Record<string, string>
  cap_add?: string[]
  read_only?: boolean | null
  tmpfs?: string[]
  user?: string | null
  stop_signal?: string | null
  stop_timeout_secs?: number | null
  init?: boolean | null
}

export interface App {
  id: string
  project_id: string
  project_name: string
  name: string
  slug: string
  source_kind: SourceKind
  build_type?: BuildType
  image?: string | null
  git_url?: string | null
  git_branch?: string | null
  dockerfile_path: string
  compose_path?: string
  compose_service?: string | null
  port: number
  memory_mb?: number | null
  cpu_millis?: number | null
  health_path?: string | null
  status: string
  current_deployment_id?: string | null
  host_port?: number | null
  domains: string[]
  primary_url?: string | null
  volumes: string[]
  last_crash?: AppCrash | null
  auto_deploy: boolean
  created_at: string
  updated_at: string
  framework?: string | null
  service_kind?: ServiceKind
  static_site?: StaticSiteSpec | null
  build_cmd?: string | null
  start_cmd?: string | null
  release_cmd?: string | null
  from_service?: string | null
  memory_high_mb?: number | null
  sleep_after_secs?: number | null
  sleeping?: boolean
  last_request_at?: string | null
  secrets_restart_needed?: boolean
  parent_app_id?: string | null
  preview_name?: string | null
  preview_expires_at?: string | null
}

export interface CreateAppRequest {
  project_id: string
  name: string
  source_kind: SourceKind
  build_type?: BuildType | null
  image?: string | null
  git_url?: string | null
  git_branch?: string | null
  dockerfile_path?: string | null
  compose_path?: string | null
  compose_service?: string | null
  port: number
  memory_mb?: number | null
  cpu_millis?: number | null
  health_path?: string | null
  volumes?: string[]
  env?: SetEnvVarRequest[]
  framework?: string | null
  service_kind?: ServiceKind | null
  build_cmd?: string | null
  start_cmd?: string | null
  release_cmd?: string | null
  from_service?: string | null
  memory_high_mb?: number | null
  sleep_after_secs?: number | null
  static_site?: StaticSiteSpec | null
  build_env?: Record<string, string>
  runtime?: RuntimeOptionsSpec | null
  health_grace_secs?: number | null
  auto_deploy?: boolean
}

export interface UpdateAppRequest {
  name?: string
  build_type?: BuildType | null
  image?: string
  git_url?: string
  git_branch?: string
  dockerfile_path?: string
  compose_path?: string | null
  compose_service?: string | null
  port?: number
  memory_mb?: number
  cpu_millis?: number
  health_path?: string
  auto_deploy?: boolean
  volumes?: string[]
  framework?: string | null
  service_kind?: ServiceKind | null
  build_cmd?: string | null
  start_cmd?: string | null
  release_cmd?: string | null
  from_service?: string | null
  memory_high_mb?: number | null
  sleep_after_secs?: number | null
  static_site?: StaticSiteSpec | null
  build_env?: Record<string, string>
  runtime?: RuntimeOptionsSpec | null
  health_grace_secs?: number | null
}

export interface AppWebhook {
  path: string
  secret: string
}

export type MetricRange = '1h' | '6h' | '24h'

export interface MetricPoint {
  ts: number
  cpu_percent: number
  memory_bytes: number
  net_rx_bps?: number | null
  net_tx_bps?: number | null
}

export interface MetricSeries {
  range: MetricRange
  step_seconds: number
  memory_total: number
  points: MetricPoint[]
}

export interface UploadImageRequest {
  content_type: string
  data_base64: string
}

export interface UpdateProfileRequest {
  name?: string
  avatar_url?: string
}

export interface ChangePasswordRequest {
  current_password: string
  new_password: string
}

export interface TotpStatus {
  enabled: boolean
  enabled_at?: string | null
  recovery_codes_left: number
}

export interface TotpEnrollment {
  secret: string
  otpauth_uri: string
  qr_svg: string
}

export interface RecoveryCodes {
  codes: string[]
}

export interface SessionInfo {
  id: string
  user_agent?: string | null
  ip?: string | null
  created_at: string
  last_active_at?: string | null
  expires_at: string
  current: boolean
}

export interface BackupReminder {
  enabled: boolean
  interval_days: number
  last_snapshot_at?: string | null
  last_snapshot_path?: string | null
  last_snapshot_bytes?: number | null
  snoozed_until?: string | null
  last_notified_at?: string | null
}

export interface DownloadedFile {
  path: string
  bytes: number
}

export interface SnapshotExportRequest {
  include_database_dumps: boolean
  include_alerts: boolean
  include_github: boolean
  passphrase?: string | null
}

export type SnapshotExportProgress =
  | { phase: 'preparing' }
  | { phase: 'downloading'; bytes: number; total_bytes?: number | null }
  | { phase: 'complete'; bytes: number }

export interface SnapshotExportResult {
  path: string
  bytes: number
  encrypted: boolean
  reminder: BackupReminder
}

export type SnapshotRestoreMode = 'merge' | 'replace'

export interface SnapshotRestoreOptions {
  mode: SnapshotRestoreMode
  restore_branding: boolean
  restore_alerts: boolean
  restore_github: boolean
  start_databases: boolean
  deploy_running_apps: boolean
}

export interface SnapshotProjectPreview {
  name: string
  slug: string
  description: string
  exists_on_target: boolean
}

type SnapshotVolumeCoverage = 'included' | 'excluded' | 'external' | 'unsupported'

export interface SnapshotAppPreview {
  project_slug: string
  name: string
  slug: string
  source_kind: SourceKind
  image?: string | null
  git_url?: string | null
  port: number
  was_running: boolean
  env_count: number
  domain_count: number
  volume_count: number
  volumes?: {
    mount_path: string
    kind: string
    read_only: boolean
    owned: boolean
    metadata: SnapshotVolumeCoverage
    coverage: SnapshotVolumeCoverage
  }[]
  exists_on_target: boolean
}

export interface SnapshotDatabasePreview {
  project_slug: string
  name: string
  slug: string
  engine: DatabaseEngine
  version: string
  was_running: boolean
  has_dump: boolean
  dump_size_bytes?: number | null
  dump_error?: string | null
  exists_on_target: boolean
}

export interface SnapshotTargetResource {
  project_slug?: string | null
  name: string
  slug: string
}

export interface SnapshotAlertChannelPreview {
  name: string
  exists_on_target: boolean
}

export interface SnapshotInspectResult {
  blocked_modes?: SnapshotRestoreMode[]
  format_version: number
  encrypted: boolean
  created_at: string
  hoplet_version: string
  source_url?: string | null
  source_org_name: string
  source_org_slug: string
  target_org_name?: string
  target_org_slug?: string
  has_logo: boolean
  has_github_app: boolean
  archive_github_app_name?: string | null
  target_has_github_app?: boolean
  target_github_app_name?: string | null
  branding_changes?: string[]
  media_count: number
  alert_channel_count: number
  alert_channels?: SnapshotAlertChannelPreview[]
  target_alert_channel_count?: number
  project_secret_count?: number
  project_secret_conflicts?: number
  project_secret_conflict_paths?: string[]
  projects: SnapshotProjectPreview[]
  apps: SnapshotAppPreview[]
  databases: SnapshotDatabasePreview[]
  target_only_projects?: SnapshotTargetResource[]
  target_only_apps?: SnapshotTargetResource[]
  target_only_databases?: SnapshotTargetResource[]
  warnings: string[]
}

export type SnapshotDatabaseDumpState =
  | 'no_dump'
  | 'skipped_existing'
  | 'scheduled'
  | 'importing'
  | 'imported'
  | 'failed'
  | 'staged_unscheduled'
  | 'unsupported_engine'

export interface SnapshotDatabaseRestoreOutcome {
  database_id?: string | null
  project_slug: string
  name: string
  slug: string
  engine: DatabaseEngine
  was_running: boolean
  has_dump: boolean
  dump_state: SnapshotDatabaseDumpState
  staged_backup_id?: string | null
  error?: string | null
}

export interface SnapshotAppDeployOutcome {
  app_id: string
  deployment_id?: string | null
  project_slug: string
  name: string
  slug: string
  status: string
  error?: string | null
}

export interface SnapshotRestoreReport {
  restore_id?: string | null
  mode: SnapshotRestoreMode
  branding_restored: boolean
  media_restored: number
  projects_created: number
  projects_skipped: number
  apps_created: number
  apps_skipped: number
  apps_deployments_queued: number
  env_vars_restored: number
  project_secrets_restored?: number
  project_secrets_skipped?: number
  domains_restored: number
  volumes_restored: number
  databases_created: number
  databases_skipped: number
  databases_provisioning: number
  database_dumps_scheduled: number
  database_dumps_unscheduled?: number
  database_dumps_succeeded?: number
  database_dumps_failed?: number
  database_outcomes?: SnapshotDatabaseRestoreOutcome[]
  app_deployments?: SnapshotAppDeployOutcome[]
  alerts_created: number
  alerts_skipped?: number
  github_restored: boolean
  completed_steps?: string[]
  warnings: string[]
}

export interface Deployment {
  id: string
  app_id: string
  status: string
  trigger: string
  image_ref?: string | null
  commit_sha?: string | null
  commit_msg?: string | null
  error?: string | null
  started_at?: string | null
  finished_at?: string | null
  created_at: string
}

export interface EnvVar {
  key: string
  value?: string | null
  is_secret: boolean
  updated_at: string
}

export interface SetEnvVarRequest {
  key: string
  value: string
  is_secret: boolean
}

export interface RevealedEnvVar {
  key: string
  value: string
}

export interface Domain {
  id: string
  host: string
  tls_mode: string
  access: AccessMode
  port?: number | null
  path?: string
  strip_path?: boolean
  internal_path?: string | null
  container_port?: number | null
  service_name?: string | null
  proxy_warning?: string | null
  created_at: string
}

export interface AddDomainRequest {
  host: string
  tls_mode: string
  access: string
  port?: number | null
  path?: string | null
  strip_path?: boolean
  internal_path?: string | null
  container_port?: number | null
  service_name?: string | null
}

export interface ComposePublishedPort {
  host_ip?: string | null
  host_port: number
  container_port: number
}

export interface ComposeServiceStatus {
  name: string
  is_primary?: boolean
  container_id?: string | null
  image?: string | null
  status: string
  ports?: number[]
  published_ports?: ComposePublishedPort[]
  cpu_percent?: number | null
  memory_bytes?: number | null
  memory_limit?: number | null
  restart_count?: number
}

export interface ComposeFileView {
  path: string
  content: string
  services?: string[]
}

export interface Database {
  id: string
  project_id: string
  project_name: string
  name: string
  engine: DatabaseEngine
  version: string
  status: string
  error?: string | null
  host: string
  port: number
  username: string
  db_name: string
  host_port?: number | null
  created_at: string
}

export interface DatabaseEngineInfo {
  engine: DatabaseEngine
  label: string
  versions: string[]
  port: number
}

export interface CreateDatabaseRequest {
  project_id: string
  name: string
  engine: DatabaseEngine
  version?: string | null
}

export interface DatabaseCredentials {
  password: string
  url: string
}

export interface Backup {
  id: string
  database_id: string
  status: string
  size_bytes?: number | null
  error?: string | null
  restorable: boolean
  /** Taken by the schedule in hoplet.toml. */
  scheduled?: boolean
  created_at: string
  finished_at?: string | null
  /** The copy in backup storage. */
  offsite?: { status: string; error?: string | null; stored_at?: string | null } | null
  /** Set on imported backups: when the dump was taken. */
  original_created_at?: string | null
}

export interface ApiToken {
  id: string
  name: string
  prefix: string
  role: string
  kind?: TokenKind
  last_ip?: string | null
  last_used_at?: string | null
  expires_at?: string | null
  created_at: string
  current?: boolean
}

export interface CreateApiTokenRequest {
  name: string
  role: Role
  expires_in_days?: number | null
}

export interface CreatedApiToken {
  token: ApiToken
  secret: string
}

export interface PairingCode {
  id: string
  code: string
  role: string
  expires_at: string
  tls_fingerprint?: string | null
  qr_svg: string
}

export interface Member {
  user_id: string
  name: string
  email: string
  avatar_url?: string | null
  role: Role
  joined_at: string
  last_login_at?: string | null
}

export interface MemberWithPassword {
  member: Member
  temporary_password: string
}

export interface AlertChannel {
  id: string
  name: string
  url_host: string
  events: AlertEvent[]
  enabled: boolean
  last_sent_at?: string | null
  last_attempt_at?: string | null
  last_error?: string | null
  created_at: string
}

export interface AuditEntry {
  id: string
  actor: string
  action: string
  target?: string | null
  detail?: string | null
  ip?: string | null
  created_at: string
  /** The API token, paired device, or connected app that acted. Absent for browser sessions. */
  token_id?: string | null
  token_name?: string | null
  token_kind?: TokenKind | null
}

export interface AuditQuery {
  limit?: number
  before?: string | null
  q?: string | null
  action?: string | null
  actor?: string | null
  since?: string | null
  until?: string | null
}

export interface AuditPage {
  legacy_window: boolean
  entries: AuditEntry[]
  next_cursor?: string | null
  has_more: boolean
}

export type SectionResult =
  | { status: 'ok' }
  | { status: 'forbidden'; message: string }
  | { status: 'error'; message: string }

export interface SettingsSectionStatuses {
  network?: SectionResult | null
  devices?: SectionResult | null
  tokens?: SectionResult | null
  members?: SectionResult | null
  alerts?: SectionResult | null
  github?: SectionResult | null
}

export interface NetworkInfo {
  public_ip?: string | null
  lan_addresses: string[]
  tailscale?: {
    dns_name?: string | null
    addresses: string[]
  } | null
  dashboard_access: AccessMode
  your_address?: string | null
  dashboard_domain?: {
    host: string
    tls_mode: string
  } | null
}

export interface GithubAppInfo {
  name: string
  slug: string
  html_url: string
  owner: string
  install_url: string
  created_at: string
  events?: string[]
}

export interface GithubStatus {
  app?: GithubAppInfo | null
  poll_interval: number
  webhook_url: string
  github_web?: string | null
  webhook_full_url?: string | null
}

export interface GithubRepo {
  full_name: string
  clone_url: string
  default_branch: string
  private: boolean
}

export interface GithubBranch {
  name: string
  default: boolean
  protected: boolean
}

export interface ServerSettingsSnapshot {
  me?: Me | null
  network?: NetworkInfo | null
  devices: ApiToken[]
  tokens: ApiToken[]
  members: Member[]
  alerts: AlertChannel[]
  github?: GithubStatus | null
  sections?: SettingsSectionStatuses
}

export interface ServerEvent {
  id: number
  kind: string
  at: string
  title: string
  detail?: string | null
  app_id?: string | null
  deployment_id?: string | null
  status?: string | null
}

export interface CachedServerSnapshot {
  system?: SystemInfo | null
  projects: Project[]
  apps: App[]
  databases: Database[]
  cached_at?: string | null
}

export interface ServerView {
  id: string
  name: string
  url: string
  accent: string
  pinned_tls_sha256?: string | null
  user_email?: string | null
  org_name?: string | null
  meta?: ServerMeta | null
  health: ServerHealth
  health_error?: string | null
  cache: CachedServerSnapshot
  backup_reminder: BackupReminder
  created_at: string
}

export interface ServersStatePayload {
  active_server_id?: string | null
  servers: ServerView[]
}

export interface TlsProbe {
  is_https: boolean
  fingerprint_sha256?: string | null
  trusted_by_roots: boolean
}

export interface ProbeServerResult {
  normalized_url: string
  tls: TlsProbe
  meta?: ServerMeta | null
  setup?: { setup_complete: boolean } | null
  needs_tls_pin_confirmation: boolean
  api_compatible: boolean
  compatibility_note?: string | null
}

export interface ServerSnapshot {
  server_id: string
  from_cache: boolean
  system?: SystemInfo | null
  projects: Project[]
  apps: App[]
  databases: Database[]
  recent_events: ServerEvent[]
  meta?: ServerMeta | null
  fetch_ms: number
}

export interface AppDetailSnapshot {
  app: App
  deployments: Deployment[]
  env: EnvVar[]
  domains: Domain[]
}

export type DeviceLoginResult =
  | { status: 'paired'; server: ServerView }
  | { status: 'second_factor_required'; challenge_token?: string | null; message: string }
  | { status: 'challenge_expired'; message: string }
  | { status: 'password_change_required'; message: string }

export interface AnsiSpan {
  text: string
  fg?: number
  bold?: boolean
  dim?: boolean
}

export interface ParsedLogLine {
  seq: number
  ts: string
  stream: string
  plain: string
  spans?: AnsiSpan[]
}

export type LogChannelFrame =
  | {
      type: 'batch'
      stream_id: string
      lines: ParsedLogLine[]
      total_buffered: number
      dropped_total: number
    }
  | {
      type: 'status'
      stream_id: string
      state: string
      message?: string | null
    }
  | {
      type: 'bench_summary'
      stream_id: string
      lines_generated: number
      scheduled_lines: number
      target_lines_per_sec: number
      target_duration_ms: number
      elapsed_ms: number
      timer_overrun_ms: number
      actual_lines_per_sec: number
      batches_emitted: number
      dropped_lines: number
    }

export interface LogQueryResult {
  total_buffered: number
  matched_count: number
  offset: number
  lines: ParsedLogLine[]
}

export type EnvDiffKind = 'added' | 'changed' | 'secret_overwrite' | 'unchanged' | 'server_only'

export interface EnvDiffItem {
  key: string
  kind: EnvDiffKind
  current_value?: string | null
  current_is_secret: boolean
  incoming_preview: string
  incoming_is_secret: boolean
  incoming_value: string
}

export interface EnvDiffPreview {
  items: EnvDiffItem[]
  added: number
  changed: number
  secret_overwrites: number
  unchanged: number
  server_only: number
  skipped_lines: number
}

export interface LocalGitStatus {
  path: string
  is_git_repo: boolean
  branch?: string | null
  head_sha?: string | null
  head_subject?: string | null
  remote_url?: string | null
  dirty_files: number
  unpushed_commits: number
  has_dockerfile: boolean
  stacks: string[]
  hoplet_toml_app?: string | null
  hoplet_toml_project?: string | null
}

export interface LocalGitDirtyFile {
  status: string
  path: string
}

export interface LocalGitDiff {
  files: LocalGitDirtyFile[]
  diff: string
  truncated: boolean
}

export interface LocalBuildEnv {
  engine: string | null
  has_buildx: boolean
  has_railpack: boolean
  can_auto_fetch_railpack: boolean
}

export interface LocalBuildProgress {
  stage: 'prepare' | 'build' | 'export' | 'upload' | 'deploy' | string
  line: string
}

export interface LocalBuildDeployResult {
  deployment: Deployment
  mode: string
  total_layers: number
  uploaded_layers: number
  cached_layers: number
  uploaded_bytes_compressed: number
}

export interface DiscoveredRepo {
  name: string
  path: string
  branch?: string | null
  head_sha?: string | null
  head_subject?: string | null
  remote_url?: string | null
  dirty_files: number
  unpushed_commits: number
  has_dockerfile: boolean
  stacks: string[]
  modified_epoch: number
  hoplet_toml_app?: string | null
  hoplet_toml_project?: string | null
}

export type TerminalFrame =
  | { type: 'output'; data: number[] }
  | { type: 'state'; state: string; message?: string | null }

export interface PerfDiagnostics {
  uptime_ms: number
  server_count: number
  log_buffers: {
    stream_id: string
    buffered_lines: number
    capacity: number
    dropped_lines: number
  }[]
  client_version: string
}

export interface CliInfo {
  installed: boolean
  binary_path?: string | null
  version?: string | null
  config_path: string
  config_exists: boolean
  active_context?: string | null
  contexts_count: number
}

export interface DesktopAppInfo {
  app_version: string
  client_version: string
  os: string
  arch: string
  registry_path: string
  token_storage_backend: 'os_keychain' | 'session_memory' | string
  session_token_count: number
  legacy_token_file_path?: string | null
  registry_recovery_notice?: string | null
  repository_url: string
  cli: CliInfo
}

export interface UpdateCheckResult {
  current_version: string
  latest_version?: string | null
  update_available: boolean
  can_install: boolean
  downloaded: boolean
  release_url: string
  published_at?: string | null
  checked_at: string
  error?: string | null
}

export interface UpdateProgress {
  downloaded: number
  total: number | null
}

// ---- hoplet.toml v2, Source Deploys, Spec Sync, Budget, Vault Secrets & Previews ----

export interface DetectHint {
  code: string
  severity: string
  message: string
}

export interface DetectReport {
  framework_id: string
  framework_label: string
  runtime: string
  package_manager?: string | null
  kind: ServiceKind
  confidence: 'high' | 'medium' | 'low'
  port: number
  build_cmd?: string | null
  start_cmd?: string | null
  release_cmd?: string | null
  static_output?: string | null
  spa: boolean
  health: {
    path?: string | null
    grace_secs: number
  }
  build_env_prefixes?: string[]
  has_dockerfile?: boolean
  has_compose?: boolean
  compose_file?: string | null
  recommended_build_type?: BuildType | null
  reason?: string | null
  hints: DetectHint[]
}

export interface MemorySpec {
  high_bytes?: number | null
  max_bytes?: number | null
}

export interface HealthSpec {
  path?: string | null
  grace_secs?: number | null
}

export type ServiceSourceSpec =
  | { kind: 'local'; path: string }
  | { kind: 'git'; url: string; branch?: string | null }
  | { kind: 'image'; image: string }

export interface ServiceSpec {
  kind?: ServiceKind | null
  build_type?: BuildType | null
  source?: ServiceSourceSpec | null
  from?: string | null
  framework?: string | null
  build?: string | null
  start?: string | null
  release?: string | null
  dockerfile?: string | null
  compose_path?: string | null
  compose_service?: string | null
  port?: number | null
  domains?: string[]
  memory?: MemorySpec | null
  cpu?: number | null
  sleep_after_secs?: number | null
  health?: HealthSpec | null
  volumes?: string[]
  env?: Record<string, string>
  build_env?: Record<string, string>
  static_site?: StaticSiteSpec | null
  runtime?: RuntimeOptionsSpec | null
  build_where?: string | null
}

export interface DatabaseSpec {
  engine: string
  version?: string | null
  memory?: MemorySpec | null
  backups?: {
    schedule: string
    keep: number
  } | null
}

export interface PreviewsSpec {
  domain: string
  tls_mode?: TlsMode | null
  access?: Access | null
  ttl_secs?: number | null
  sleep_after_secs?: number | null
  services?: string[]
  auto?: boolean
  memory?: MemorySpec | null
  env?: Record<string, string>
}

export interface ProjectSpec {
  version: number
  project: {
    name: string
    server?: string | null
    node?: string | null
  }
  defaults?: {
    memory?: MemorySpec | null
    sleep_after_secs?: number | null
    build_where?: string | null
  } | null
  sync?: {
    annotate?: boolean
  } | null
  services: Record<string, ServiceSpec>
  databases?: Record<string, DatabaseSpec>
  previews?: PreviewsSpec | null
}

export interface SpecChange {
  path: string
  op: 'add' | 'change' | 'remove'
  old?: unknown
  new?: unknown
}

export interface SpecHead {
  project_id: string
  revision: number
  hash: string
  service_hashes: Record<string, string>
  spec: ProjectSpec
  source_text?: string | null
}

export interface SpecRevisionSummary {
  id: string
  project_id: string
  revision: number
  hash: string
  origin: string
  author_id?: string | null
  author_name?: string | null
  summary: string
  created_at: string
}

export interface SpecRevisionDetail {
  summary: SpecRevisionSummary
  spec: ProjectSpec
  source_text?: string | null
}

export type BudgetSeverity = 'ok' | 'warning' | 'error'

export interface BudgetItem {
  kind: string
  name: string
  project_name?: string | null
  memory_high_bytes: number
  memory_max_bytes: number
  sleeping: boolean
}

export interface BudgetReport {
  host_total_bytes: number
  system_reserve_bytes: number
  databases_bytes: number
  server_overhead_bytes: number
  available_bytes: number
  guaranteed_high_bytes: number
  worst_case_max_bytes: number
  overcommit_ratio: number
  max_overcommit_ratio: number
  status: BudgetSeverity
  memory_high_supported: boolean
  warnings: string[]
  errors: string[]
  items: BudgetItem[]
}

export interface PlanValidationIssue {
  severity: string
  path: string
  message: string
  fix_hint?: string | null
}

export interface SpecPlanRequest {
  spec?: ProjectSpec | null
  toml?: string | null
  base_revision?: number | null
  origin?: string | null
  changed_sources?: string[]
}

export interface SpecPlan {
  id: string
  project_id: string
  base_revision: number
  head_revision: number
  target_revision: number
  spec_hash: string
  spec: ProjectSpec
  changes: SpecChange[]
  rebuild_services: string[]
  budget: BudgetReport
  validation_issues: PlanValidationIssue[]
  warnings: string[]
  errors: string[]
  requires_approval: boolean
  destructive_ops: string[]
  approval_status: string
  rendered_diff: string
  origin: string
  created_by?: string | null
  created_at: string
  expires_at: string
}

export interface ConflictOrigin {
  origin: string
  author?: string | null
  revision: number
  at: string
}

export interface AutoMergedField {
  path: string
  from: string
  change: string
}

export interface FieldConflict {
  path: string
  base?: unknown
  local?: unknown
  remote?: unknown
  remote_origin?: ConflictOrigin | null
}

export interface SpecConflict {
  kind: string
  project: string
  base_revision: number
  head_revision: number
  local_hash: string
  auto_merged: AutoMergedField[]
  conflicts: FieldConflict[]
  choices: string[]
}

export interface SpecMergeRequest {
  base_revision: number
  spec?: ProjectSpec | null
  toml?: string | null
  strategy?: 'keep_local' | 'take_remote' | 'per_field' | null
  fields?: Record<string, 'local' | 'remote'> | null
  overrides?: Record<string, unknown> | null
}

export interface SpecMergeResponse {
  status: 'merged' | 'conflict'
  head_revision: number
  merged_spec?: ProjectSpec | null
  auto_merged: AutoMergedField[]
  conflict?: SpecConflict | null
}

export interface SpecApplyRequest {
  plan_id: string
  expected_head: number
  acknowledge_warnings?: boolean
}

export interface SpecApplyResult {
  status: 'applied' | 'pending_approval' | 'failed'
  plan_id: string
  revision?: number | null
  spec_hash?: string | null
  deployment_ids: string[]
  message?: string | null
  failed_phase?: string | null
}

export type SpecPlanOutcome =
  | { outcome: 'planned'; plan: SpecPlan }
  | { outcome: 'conflict'; conflict: SpecConflict }

export type SpecApplyOutcome =
  | { outcome: 'applied'; result: SpecApplyResult }
  | { outcome: 'pending_approval'; result: SpecApplyResult }
  | { outcome: 'conflict'; conflict: SpecConflict }

export interface RuntimeDriftItem {
  service: string
  kind: string
  expected: string
  actual: string
}

export interface DriftReport {
  project_id: string
  head_revision: number
  head_hash: string
  base_revision?: number | null
  local_drift: SpecChange[]
  remote_drift: SpecChange[]
  runtime_drift: RuntimeDriftItem[]
  conflict?: SpecConflict | null
  in_sync: boolean
}

export interface McpPolicySetting {
  mcp_apply: 'allow' | 'approval' | 'deny'
}

export type RemoteMcpIssue =
  | 'no_domain'
  | 'no_https'
  | 'not_public'
  | 'private_certificate'
  | 'headless'

export interface RemoteMcpStatus {
  enabled: boolean
  url?: string | null
  issue?: RemoteMcpIssue | null
}

export interface McpConnection {
  id: string
  /** Name the app gave itself. Not verified; always show `client_host` next to it. */
  name: string
  /** Host approvals are sent back to, e.g. `chatgpt.com`. */
  client_host: string
  role: Role
  /** Absent for connections limited by role only. */
  scope_policy?: McpScopePolicy | null
  last_ip?: string | null
  last_used_at?: string | null
  created_at: string
}

export interface ProjectSecretMeta {
  path: string
  version: number
  created_by?: string | null
  updated_at: string
  referenced_by: string[]
  needs_restart: boolean
  sealed?: boolean
}

export interface RevealedSecret {
  path: string
  value: string
  version: number
}

export interface PreviewInfo {
  id: string
  parent_app_id: string
  parent_app_name: string
  project_id: string
  preview_name: string
  git_branch?: string | null
  pr_number?: number | null
  status: string
  sleeping: boolean
  last_request_at?: string | null
  url?: string | null
  domains: string[]
  memory_mb?: number | null
  sleep_after_secs?: number | null
  expires_at?: string | null
  ttl_seconds?: number | null
  created_by_connection_id?: string | null
  created_by_client?: string | null
  ephemeral_db_id?: string | null
  database_engine?: string | null
  database_status?: string | null
  created_at: string
  updated_at: string
}

export interface CreatePreviewRequest {
  preview_name: string
  git_branch?: string | null
  image_ref?: string | null
  source_dir?: string | null
  pr_number?: number | null
  defer_deploy?: boolean
  ttl_seconds?: number | null
  sleep_after_idle_secs?: number | null
  database?: string | null
  memory_mb?: number | null
}

export interface LocalSyncState {
  server: string
  project_id: string
  base_revision: number
  base_hash: string
}

export interface LocalHopletTomlState {
  dir: string
  path: string
  exists: boolean
  version?: number | null
  raw_text?: string | null
  raw_sha256?: string | null
  spec?: ProjectSpec | null
  spec_hash?: string | null
  parse_error?: string | null
  validation_errors: string[]
  sync_state?: LocalSyncState | null
}

export interface LocalHopletTomlPatchResult {
  path: string
  previous_text: string
  next_text: string
  spec_hash: string
  changed: boolean
}

export interface DiscoveredPort {
  container_port: number
  protocol: string
  host_ip?: string | null
  host_port?: number | null
}

export interface DiscoveredMount {
  kind: string
  source: string
  destination: string
  read_only: boolean
}

export interface DiscoveredEnvVar {
  key: string
  preview_value?: string | null
  is_secret_guess: boolean
  secret_reason?: string | null
}

export interface DiscoveredDomain {
  host: string
  tls_mode: 'auto' | 'internal' | 'tailscale' | 'off'
  source: string
  service_port?: number | null
}

export interface DiscoveredContainer {
  id: string
  name: string
  state: string
  image: string
  image_digest?: string | null
  image_id?: string | null
  origin: string
  stack?: string | null
  service?: string | null
  ports: DiscoveredPort[]
  detected_port?: number | null
  mounts: DiscoveredMount[]
  networks: string[]
  env: DiscoveredEnvVar[]
  domains: DiscoveredDomain[]
  restart_policy?: string | null
  memory_mb?: number | null
  cpu_millis?: number | null
  command?: string[] | null
  entrypoint?: string[] | null
  health_path?: string | null
  created_at?: string | null
}

export interface AdoptPreviewRequest {
  container_id: string
  project_id?: string | null
  app_name?: string | null
  port?: number | null
  memory_mb?: number | null
  health_path?: string | null
  domains?: AddDomainRequest[] | null
  secret_keys?: string[] | null
  plain_keys?: string[] | null
  stop_old?: boolean
}

export interface AdoptEnvPreview {
  key: string
  is_secret: boolean
  secret_reason?: string | null
}

export interface AdoptQuadletFile {
  filename: string
  content: string
}

export interface AdoptPreview {
  container: DiscoveredContainer
  app_name: string
  project_id?: string | null
  project_name?: string | null
  image: string
  port: number
  health_path?: string | null
  memory_mb?: number | null
  cpu_millis?: number | null
  mounts: DiscoveredMount[]
  domains: AddDomainRequest[]
  env_keys: AdoptEnvPreview[]
  hoplet_toml: string
  quadlet_container: string
  quadlet_network: string
  quadlet_files?: AdoptQuadletFile[]
  cutover_strategy: string
  warnings: string[]
}

export interface AdoptExecuteRequest {
  container_id: string
  project_id: string
  app_name?: string | null
  port?: number | null
  memory_mb?: number | null
  health_path?: string | null
  domains?: AddDomainRequest[] | null
  secret_keys?: string[] | null
  plain_keys?: string[] | null
  stop_old?: boolean
  remove_old?: boolean
}

export interface AdoptExecuteResult {
  app: App
  deployment: Deployment
  old_container_id: string
  old_container_stopped: boolean
  old_container_removed: boolean
  domains_registered: string[]
  volumes_preserved: DiscoveredMount[]
  secrets_encrypted: number
  hoplet_toml: string
  quadlet_container: string
  quadlet_network: string
  quadlet_files?: AdoptQuadletFile[]
  proxy_synced?: boolean
  warnings?: string[]
}
