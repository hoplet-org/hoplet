/**
 * Single typed IPC adapter between the React UI and the Rust Tauri core (§5.1).
 *
 * The webview NEVER calls fetch() directly against Hoplet servers and NEVER sees
 * bearer tokens. All networking, TLS pinning, keychain access, and stream
 * buffering happen in Rust.
 */
import type {
  CreateWebhookInput,
  UpdateWebhookInput,
  WebhookDeliveryInfo,
  WebhookInfo,
} from '@hoplet/ui/app/automation-webhooks'
import type { AppEnvironment } from '@hoplet/ui/app/app-environment'
import type {
  ApprovalChannelConfig,
  ApprovalChannelInput,
  ApprovalDecisionKind,
  ApprovalRequestInfo,
} from '@hoplet/ui/app/approvals'
import type { MachineGatewayEndpoint, MachineGatewayInfo } from '@hoplet/ui/app/machine-gateway'
import type { MachineInfo, MachineInvitationInfo, MachineProjectInfo, MachineRole } from '@hoplet/ui/app/machines'
import type { BackupStorageInfo, ConnectStorageInput, OffsiteCopyInfo } from '@hoplet/ui/app/backup-storage'
import type { TelemetryInfo } from '@hoplet/ui/app/telemetry'
import { Channel, invoke as tauriInvoke } from '@tauri-apps/api/core'
import type { InvokeArgs } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { openUrl } from '@tauri-apps/plugin-opener'
import type {
  AccessMode,
  AddDomainRequest,
  AdoptExecuteRequest,
  AdoptExecuteResult,
  AdoptPreview,
  AdoptPreviewRequest,
  AlertChannel,
  AlertEvent,
  ApiToken,
  App,
  AppDetailSnapshot,
  AppWebhook,
  AuditPage,
  AuditQuery,
  Backup,
  BackupReminder,
  BudgetReport,
  ChangePasswordRequest,
  ComposeFileView,
  ComposeServiceStatus,
  CreateApiTokenRequest,
  CreateAppRequest,
  CreateDatabaseRequest,
  CreatedApiToken,
  CreatePreviewRequest,
  Database,
  DatabaseCredentials,
  DatabaseEngineInfo,
  Deployment,
  DesktopAppInfo,
  DetectReport,
  DeviceLoginResult,
  DiscoveredContainer,
  DiscoveredRepo,
  Domain,
  DownloadedFile,
  DriftReport,
  EnvDiffItem,
  EnvDiffPreview,
  EnvVar,
  GithubBranch,
  GithubRepo,
  GithubStatus,
  LocalBuildDeployResult,
  LocalBuildEnv,
  LocalBuildProgress,
  LocalGitDiff,
  LocalGitStatus,
  LocalHopletTomlPatchResult,
  LocalHopletTomlState,
  LogChannelFrame,
  LogQueryResult,
  McpConnection,
  McpPolicySetting,
  Member,
  MemberWithPassword,
  MetricRange,
  MetricSeries,
  NetworkInfo,
  Organization,
  PairingCode,
  PerfDiagnostics,
  PreviewInfo,
  ProbeServerResult,
  Project,
  ProjectSecretMeta,
  RecoveryCodes,
  RemoteMcpStatus,
  RevealedEnvVar,
  RevealedSecret,
  Role,
  ServerEvent,
  ServerHealth,
  ServerMeta,
  ServerSettingsSnapshot,
  ServerSnapshot,
  ServersStatePayload,
  ServerView,
  SessionInfo,
  SetEnvVarRequest,
  SnapshotExportProgress,
  SnapshotExportRequest,
  SnapshotExportResult,
  SnapshotInspectResult,
  SnapshotRestoreOptions,
  SnapshotRestoreReport,
  SpecApplyOutcome,
  SpecApplyRequest,
  SpecChange,
  SpecHead,
  SpecMergeRequest,
  SpecMergeResponse,
  SpecPlan,
  SpecPlanOutcome,
  SpecPlanRequest,
  SpecRevisionDetail,
  SpecRevisionSummary,
  TerminalFrame,
  TotpEnrollment,
  TotpStatus,
  UpdateAppRequest,
  UpdateCheckResult,
  UpdateProgress,
  UpdateProfileRequest,
  UploadImageRequest,
  User,
} from './types'
import type { McpScopePolicy } from '@hoplet/ui/lib/mcp-policy'

/** Counts something by name. Rust drops it while telemetry is off, or if it isn't on the list. */
export function countTelemetry(group: 'view' | 'error.ui' | 'error.command', name: string) {
  void tauriInvoke('telemetry_count', { group, name }).catch(() => {})
}

async function invoke<T>(command: string, args?: InvokeArgs): Promise<T> {
  try {
    return await tauriInvoke<T>(command, args)
  } catch (e) {
    countTelemetry('error.command', command)
    throw e
  }
}

export const desktopApi = {
  // ---- Server Registry ----
  listServers: () => invoke<ServersStatePayload>('list_servers'),
  probeServer: (url: string, acceptFingerprint?: string) =>
    invoke<ProbeServerResult>('probe_server', {
      url,
      acceptFingerprint: acceptFingerprint ?? null,
    }),
  initServerSetup: (args: {
    url: string
    pinnedTlsSha256?: string | null
    serverName?: string
    setupToken: string
    orgName: string
    name: string
    email: string
    password: string
  }) => invoke<ServerView>('init_server_setup', args),
  pairServer: (args: {
    url: string
    code: string
    serverName?: string
    pinnedTlsSha256?: string | null
    replaceServerId?: string | null
  }) => invoke<ServerView>('pair_server', args),
  loginServer: (args: {
    url: string
    email: string
    password: string
    totpCode?: string
    challengeToken?: string
    newPassword?: string
    serverName?: string
    pinnedTlsSha256?: string | null
    replaceServerId?: string | null
  }) => invoke<DeviceLoginResult>('login_server', args),
  selectServer: (serverId: string) => invoke<boolean>('select_server', { serverId }),
  removeServer: (serverId: string) => invoke<boolean>('remove_server', { serverId }),
  reorderServers: (orderedIds: string[]) => invoke<void>('reorder_servers', { orderedIds }),
  updateServer: (serverId: string, args: { name?: string; accent?: string }) =>
    invoke<ServerView>('update_server', {
      serverId,
      name: args.name ?? null,
      accent: args.accent ?? null,
    }),
  updateServerTlsPin: (serverId: string, pinnedTlsSha256: string | null) =>
    invoke<ServerView>('update_server_tls_pin', {
      serverId,
      pinnedTlsSha256,
    }),
  reconnectServer: (serverId: string) => invoke<void>('reconnect_server', { serverId }),
  setNotificationsEnabled: (enabled: boolean) =>
    invoke<void>('set_notifications_enabled', { enabled }),

  // ---- Telemetry ----
  getTelemetry: () => invoke<TelemetryInfo>('get_telemetry'),
  setTelemetry: (enabled: boolean) => invoke<TelemetryInfo>('set_telemetry', { enabled }),
  telemetryNoticeShown: () => invoke<TelemetryInfo>('telemetry_notice_shown'),
  previewTelemetry: () => invoke<unknown>('preview_telemetry'),

  // ---- Projects & Apps ----
  getServerSnapshot: (serverId: string) =>
    invoke<ServerSnapshot>('get_server_snapshot', { serverId }),
  getAppDetail: (serverId: string, appId: string) =>
    invoke<AppDetailSnapshot>('get_app_detail', { serverId, appId }),
  createProject: (serverId: string, name: string, description?: string) =>
    invoke<Project>('create_project', { serverId, name, description }),
  updateProject: (serverId: string, projectId: string, name?: string, description?: string) =>
    invoke<Project>('update_project', { serverId, projectId, name, description }),
  deleteProject: (
    serverId: string,
    projectId: string,
    opts?: { databasesAction?: 'move' | 'delete'; targetProjectId?: string | null },
  ) =>
    invoke<void>('delete_project', {
      serverId,
      projectId,
      databasesAction: opts?.databasesAction ?? 'delete',
      targetProjectId: opts?.targetProjectId ?? null,
    }),
  createApp: (serverId: string, req: CreateAppRequest) =>
    invoke<App>('create_app', { serverId, req }),
  updateApp: (serverId: string, appId: string, req: UpdateAppRequest) =>
    invoke<App>('update_app', { serverId, appId, req }),
  deleteApp: (serverId: string, appId: string) =>
    invoke<void>('delete_app', { serverId, appId }),
  appAction: (serverId: string, appId: string, action: 'deploy' | 'start' | 'restart' | 'stop') =>
    invoke<Deployment | App>('app_action', { serverId, appId, action }),
  rollbackDeployment: (serverId: string, deploymentId: string) =>
    invoke<Deployment>('rollback_deployment', { serverId, deploymentId }),
  cancelDeployment: (serverId: string, deploymentId: string) =>
    invoke<Deployment>('cancel_deployment', { serverId, deploymentId }),
  addDomain: (serverId: string, appId: string, req: AddDomainRequest) =>
    invoke<Domain>('add_domain', { serverId, appId, req }),
  deleteDomain: (serverId: string, appId: string, domainId: string) =>
    invoke<void>('delete_domain', { serverId, appId, domainId }),
  listComposeServices: (serverId: string, appId: string) =>
    invoke<ComposeServiceStatus[]>('list_compose_services', { serverId, appId }),
  composeServiceAction: (
    serverId: string,
    appId: string,
    service: string,
    action: 'start' | 'stop' | 'restart',
  ) =>
    invoke<ComposeServiceStatus[]>('compose_service_action', {
      serverId,
      appId,
      service,
      action,
    }),
  getComposeFile: (serverId: string, appId: string) =>
    invoke<ComposeFileView>('get_compose_file', { serverId, appId }),

  // ---- Databases & Backups ----
  listDatabaseEngines: (serverId: string) =>
    invoke<DatabaseEngineInfo[]>('list_database_engines', { serverId }),
  createDatabase: (serverId: string, req: CreateDatabaseRequest) =>
    invoke<Database>('create_database', { serverId, req }),
  deleteDatabase: (serverId: string, dbId: string) =>
    invoke<void>('delete_database', { serverId, dbId }),
  databaseAction: (serverId: string, dbId: string, action: 'start' | 'stop') =>
    invoke<Database>('database_action', { serverId, dbId, action }),
  revealDatabase: (serverId: string, dbId: string) =>
    invoke<DatabaseCredentials>('reveal_database', { serverId, dbId }),
  listBackups: (serverId: string, dbId: string) =>
    invoke<Backup[]>('list_backups', { serverId, dbId }),
  createBackup: (serverId: string, dbId: string) =>
    invoke<Backup>('create_backup', { serverId, dbId }),
  restoreBackup: (serverId: string, backupId: string) =>
    invoke<void>('restore_backup', { serverId, backupId }),
  deleteBackup: (serverId: string, backupId: string) =>
    invoke<void>('delete_backup', { serverId, backupId }),

  // ---- Server Settings, Team, Alerts, Devices & Audit ----
  getServerSettings: (serverId: string) =>
    invoke<ServerSettingsSnapshot>('get_server_settings', { serverId }),
  queryAudit: (serverId: string, query?: AuditQuery) =>
    invoke<AuditPage>('query_audit', { serverId, query: query ?? null }),
  updateOrganization: (
    serverId: string,
    req: {
      name?: string
      logo_url?: string
      accent_color?: string
      env_label?: string
      env_color?: string
    },
  ) => invoke<Organization>('update_organization', { serverId, req }),
  uploadOrgLogo: (serverId: string, req: UploadImageRequest) =>
    invoke<Organization>('upload_org_logo', { serverId, req }),
  deleteOrgLogo: (serverId: string) => invoke<Organization>('delete_org_logo', { serverId }),
  fetchMediaDataUrl: (serverId: string, path: string) =>
    invoke<string>('fetch_media_data_url', { serverId, path }),
  fetchExternalImageDataUrl: (url: string) =>
    invoke<string>('fetch_external_image_data_url', { url }),
  getMe: (serverId: string) => invoke<import('./types').Me>('get_me', { serverId }),
  listSessions: (serverId: string) => invoke<SessionInfo[]>('list_sessions', { serverId }),
  revokeSession: (serverId: string, sessionId: string) =>
    invoke<void>('revoke_session', { serverId, sessionId }),

  // ---- Backup storage ----
  backupStorage: (serverId: string) =>
    invoke<{ connected: boolean; storage?: BackupStorageInfo | null }>('backup_storage', { serverId }),
  connectBackupStorage: (serverId: string, request: ConnectStorageInput) =>
    invoke<{ recovery_key: string; recovery_key_is_new: boolean }>('connect_backup_storage', { serverId, request }),
  checkBackupStorage: (serverId: string) =>
    invoke<{ ok: boolean; error?: string | null }>('check_backup_storage', { serverId }),
  revealBackupRecoveryKey: (serverId: string) => invoke<string>('reveal_backup_recovery_key', { serverId }),
  disconnectBackupStorage: (serverId: string) => invoke<void>('disconnect_backup_storage', { serverId }),
  listOffsiteCopies: (serverId: string) => invoke<OffsiteCopyInfo[]>('list_offsite_copies', { serverId }),
  deleteOffsiteCopy: (serverId: string, key: string) => invoke<void>('delete_offsite_copy', { serverId, key }),
  importBackup: (serverId: string, dbId: string, key: string) =>
    invoke<Backup>('import_backup', { serverId, dbId, key }),

  // ---- Metrics, Webhooks & Backup Downloads ----
  getMetrics: (
    serverId: string,
    target: { kind: 'host' } | { kind: 'app'; id: string } | { kind: 'database'; id: string },
    range: MetricRange,
  ) =>
    invoke<MetricSeries>('get_metrics', {
      serverId,
      targetKind: target.kind,
      targetId: target.kind === 'host' ? null : target.id,
      range,
    }),
  getAppEnvironment: (serverId: string, appId: string) =>
    invoke<{ environment: AppEnvironment }>('get_app_environment', { serverId, appId }),
  setAppEnvironment: (serverId: string, appId: string, environment: AppEnvironment) =>
    invoke<{ environment: AppEnvironment }>('set_app_environment', { serverId, appId, req: { environment } }),
  getAppWebhook: (serverId: string, appId: string) =>
    invoke<AppWebhook>('get_app_webhook', { serverId, appId }),
  rotateAppWebhook: (serverId: string, appId: string) =>
    invoke<AppWebhook>('rotate_app_webhook', { serverId, appId }),
  downloadBackup: (serverId: string, backupId: string, destPath: string) =>
    invoke<DownloadedFile>('download_backup', { serverId, backupId, destPath }),

  // ---- Account Profile, Password & Two-Factor (TOTP) ----
  updateProfile: (serverId: string, req: UpdateProfileRequest) =>
    invoke<User>('update_profile', { serverId, req }),
  uploadAvatar: (serverId: string, req: UploadImageRequest) =>
    invoke<User>('upload_avatar', { serverId, req }),
  deleteAvatar: (serverId: string) => invoke<User>('delete_avatar', { serverId }),
  changePassword: (serverId: string, req: ChangePasswordRequest) =>
    invoke<void>('change_password', { serverId, req }),
  getTotpStatus: (serverId: string) => invoke<TotpStatus>('get_totp_status', { serverId }),
  totpSetup: (serverId: string, password: string) =>
    invoke<TotpEnrollment>('totp_setup', { serverId, password }),
  totpEnable: (serverId: string, code: string) =>
    invoke<RecoveryCodes>('totp_enable', { serverId, code }),
  totpDisable: (serverId: string, password: string, code: string) =>
    invoke<void>('totp_disable', { serverId, password, code }),
  totpRegenerateRecoveryCodes: (serverId: string, password: string, code: string) =>
    invoke<RecoveryCodes>('totp_regenerate_recovery_codes', { serverId, password, code }),
  saveTextFile: (path: string, content: string) =>
    invoke<number>('save_text_file', { path, content }),

  // ---- Full Portable Server Snapshots & Periodic Reminders ----
  exportServerSnapshot: (
    serverId: string,
    req: SnapshotExportRequest,
    destPath: string,
    onProgress?: (progress: SnapshotExportProgress) => void,
  ) => {
    const channel = new Channel<SnapshotExportProgress>()
    if (onProgress) {
      channel.onmessage = onProgress
    }
    return invoke<SnapshotExportResult>('export_server_snapshot', {
      serverId,
      req,
      destPath,
      onProgress: channel,
    })
  },
  inspectServerSnapshot: (serverId: string, archivePath: string, passphrase?: string | null) =>
    invoke<SnapshotInspectResult>('inspect_server_snapshot', {
      serverId,
      archivePath,
      passphrase: passphrase?.trim() ? passphrase : null,
    }),
  restoreServerSnapshot: (
    serverId: string,
    archivePath: string,
    options: SnapshotRestoreOptions,
    passphrase?: string | null,
  ) =>
    invoke<SnapshotRestoreReport>('restore_server_snapshot', {
      serverId,
      archivePath,
      passphrase: passphrase?.trim() ? passphrase : null,
      options,
    }),
  getSnapshotRestoreStatus: (serverId: string, restoreId: string) =>
    invoke<SnapshotRestoreReport>('get_snapshot_restore_status', { serverId, restoreId }),
  setBackupReminder: (serverId: string, enabled: boolean, intervalDays: number) =>
    invoke<BackupReminder>('set_backup_reminder', { serverId, enabled, intervalDays }),
  snoozeBackupReminder: (serverId: string, hours = 24) =>
    invoke<BackupReminder>('snooze_backup_reminder', { serverId, hours }),
  addMember: (serverId: string, req: { name: string; email: string; role: Role }) =>
    invoke<MemberWithPassword>('add_member', { serverId, req }),
  updateMember: (serverId: string, userId: string, req: { role: Role }) =>
    invoke<Member>('update_member', { serverId, userId, req }),
  removeMember: (serverId: string, userId: string) =>
    invoke<void>('remove_member', { serverId, userId }),
  resetMemberPassword: (serverId: string, userId: string) =>
    invoke<MemberWithPassword>('reset_member_password', { serverId, userId }),
  createAlertChannel: (
    serverId: string,
    req: { name: string; url: string; events: AlertEvent[] },
  ) => invoke<{ channel: unknown; signing_secret: string }>('create_alert_channel', { serverId, req }),
  updateAlertChannel: (
    serverId: string,
    id: string,
    req: { name?: string; events?: AlertEvent[]; enabled?: boolean },
  ) => invoke<AlertChannel>('update_alert_channel', { serverId, id, req }),
  testAlertChannel: (serverId: string, id: string) =>
    invoke<{ ok: boolean; error?: string | null }>('test_alert_channel', { serverId, id }),
  deleteAlertChannel: (serverId: string, id: string) =>
    invoke<void>('delete_alert_channel', { serverId, id }),
  listApprovals: (serverId: string) => invoke<ApprovalRequestInfo[]>('list_approvals', { serverId }),
  getApproval: (serverId: string, planId: string) =>
    invoke<ApprovalRequestInfo>('get_approval', { serverId, planId }),
  decideApproval: (serverId: string, planId: string, decision: ApprovalDecisionKind, reason?: string) =>
    invoke<ApprovalRequestInfo>('decide_approval', { serverId, planId, req: { decision, reason } }),
  getApprovalChannel: (serverId: string, channelId: string) =>
    invoke<ApprovalChannelConfig | null>('get_approval_channel', { serverId, channelId }),
  saveApprovalChannel: (serverId: string, channelId: string, req: ApprovalChannelInput) =>
    invoke<ApprovalChannelConfig>('save_approval_channel', { serverId, channelId, req }),
  disableApprovalChannel: (serverId: string, channelId: string) =>
    invoke<void>('disable_approval_channel', { serverId, channelId }),
  listWebhooks: (serverId: string) => invoke<WebhookInfo[]>('list_webhooks', { serverId }),
  createWebhook: (serverId: string, req: CreateWebhookInput) =>
    invoke<{ webhook: WebhookInfo; signing_secret?: string | null }>('create_webhook', { serverId, req }),
  updateWebhook: (serverId: string, id: string, req: UpdateWebhookInput) =>
    invoke<WebhookInfo>('update_webhook', { serverId, id, req }),
  deleteWebhook: (serverId: string, id: string) => invoke<void>('delete_webhook', { serverId, id }),
  testWebhook: (serverId: string, id: string) =>
    invoke<WebhookDeliveryInfo>('test_webhook', { serverId, id }),
  listWebhookDeliveries: (serverId: string, id: string) =>
    invoke<WebhookDeliveryInfo[]>('list_webhook_deliveries', { serverId, id }),
  createToken: (serverId: string, req: CreateApiTokenRequest) =>
    invoke<CreatedApiToken>('create_token', { serverId, req }),
  revokeToken: (serverId: string, tokenId: string) =>
    invoke<void>('revoke_token', { serverId, tokenId }),
  getGithubStatus: (serverId: string) =>
    invoke<GithubStatus>('get_github_status', { serverId }),
  listGithubRepos: (serverId: string) =>
    invoke<GithubRepo[]>('list_github_repos', { serverId }),
  listGithubBranches: (serverId: string, owner: string, repo: string) =>
    invoke<GithubBranch[]>('list_github_branches', { serverId, owner, repo }),
  connectGithubApp: (serverId: string, organization?: string) =>
    invoke<GithubStatus>('connect_github_app', {
      serverId,
      organization: organization?.trim() || null,
    }),
  cancelGithubConnect: () => invoke<void>('cancel_github_connect'),
  disconnectGithub: (serverId: string) =>
    invoke<void>('disconnect_github', { serverId }),
  listDevices: (serverId: string) => invoke<ApiToken[]>('list_devices', { serverId }),
  createPairingCode: (
    serverId: string,
    opts?: { role?: Role; expiresInSecs?: number },
  ) =>
    invoke<PairingCode>('create_pairing_code', {
      serverId,
      role: opts?.role ?? null,
      expiresInSecs: opts?.expiresInSecs ?? null,
    }),
  revokeDevice: (serverId: string, deviceId: string) =>
    invoke<void>('revoke_device', { serverId, deviceId }),
  listMachines: (serverId: string) => invoke<MachineInfo[]>('list_machines', { serverId }),
  createMachine: (serverId: string, name: string, roles: MachineRole[]) =>
    invoke<MachineInvitationInfo>('create_machine', { serverId, name, roles }),
  getMachineGateway: (serverId: string, machineId: string) =>
    invoke<MachineGatewayInfo>('get_machine_gateway', { serverId, machineId }),
  approveMachineGateway: (serverId: string, machineId: string, endpoint: MachineGatewayEndpoint) =>
    invoke<MachineGatewayInfo>('approve_machine_gateway', { serverId, machineId, endpoint }),
  withdrawMachineGateway: (serverId: string, machineId: string) =>
    invoke<void>('withdraw_machine_gateway', { serverId, machineId }),
  inviteMachine: (serverId: string, machineId: string) =>
    invoke<MachineInvitationInfo>('invite_machine', { serverId, machineId }),
  drainMachine: (serverId: string, machineId: string) =>
    invoke<MachineInfo>('drain_machine', { serverId, machineId }),
  resumeMachine: (serverId: string, machineId: string) =>
    invoke<MachineInfo>('resume_machine', { serverId, machineId }),
  revokeMachine: (serverId: string, machineId: string) =>
    invoke<MachineInfo>('revoke_machine', { serverId, machineId }),
  listMachineProjects: (serverId: string, machineId: string) =>
    invoke<MachineProjectInfo[]>('list_machine_projects', { serverId, machineId }),
  setMachineGrant: (serverId: string, machineId: string, projectId: string, granted: boolean) =>
    invoke<void>('set_machine_grant', { serverId, machineId, projectId, granted }),

  // ---- Rust High-Perf Log Engine ----
  startAppLogs: (
    serverId: string,
    appId: string,
    streamId: string,
    onFrame: (frame: LogChannelFrame) => void,
    tail = 500,
    service?: string | null,
  ) => {
    const channel = new Channel<LogChannelFrame>()
    channel.onmessage = onFrame
    return invoke<void>('start_app_logs', {
      serverId,
      appId,
      streamId,
      tail,
      service: service ?? null,
      onFrame: channel,
    })
  },
  startDeployLogs: (
    serverId: string,
    deploymentId: string,
    streamId: string,
    onFrame: (frame: LogChannelFrame) => void,
  ) => {
    const channel = new Channel<LogChannelFrame>()
    channel.onmessage = onFrame
    return invoke<void>('start_deploy_logs', {
      serverId,
      deploymentId,
      streamId,
      onFrame: channel,
    })
  },
  startLogBenchmark: (
    streamId: string,
    linesPerSec: number,
    durationSecs: number,
    onFrame: (frame: LogChannelFrame) => void,
  ) => {
    const channel = new Channel<LogChannelFrame>()
    channel.onmessage = onFrame
    return invoke<void>('start_log_benchmark', {
      streamId,
      linesPerSec,
      durationSecs,
      onFrame: channel,
    })
  },
  stopLogStream: (streamId: string) => invoke<void>('stop_log_stream', { streamId }),
  queryLogBuffer: (args: {
    streamId: string
    filter?: string
    streamFilter?: string
    offset: number
    limit: number
  }) => invoke<LogQueryResult>('query_log_buffer', args),
  getPerfDiagnostics: () => invoke<PerfDiagnostics>('get_perf_diagnostics'),
  getAppInfo: () => invoke<DesktopAppInfo>('get_app_info'),
  checkDesktopUpdates: () => invoke<UpdateCheckResult>('check_desktop_updates'),
  downloadDesktopUpdate: (onProgress: (progress: UpdateProgress) => void) => {
    const channel = new Channel<UpdateProgress>()
    channel.onmessage = onProgress
    return invoke<void>('download_desktop_update', { onProgress: channel })
  },
  installDesktopUpdate: () => invoke<void>('install_desktop_update'),
  openExternalUrl: async (url: string) => {
    try {
      await openUrl(url)
    } catch {
      window.open(url, '_blank', 'noopener,noreferrer')
    }
  },
  /** Opens a scoped MCP install link without falling back to window.open. */
  openMcpInstallLink: async (url: string) => {
    await openUrl(url)
  },

  // ---- Env Vars (Full CRUD + Local .env Diff) ----
  setEnvVar: (serverId: string, appId: string, req: SetEnvVarRequest) =>
    invoke<EnvVar>('set_env_var', { serverId, appId, req }),
  revealEnvVar: (serverId: string, appId: string, key: string) =>
    invoke<RevealedEnvVar>('reveal_env_var', { serverId, appId, key }),
  deleteEnvVar: (serverId: string, appId: string, key: string) =>
    invoke<void>('delete_env_var', { serverId, appId, key }),
  previewEnvDiff: (serverId: string, appId: string, dotenvContent: string) =>
    invoke<EnvDiffPreview>('preview_env_diff', { serverId, appId, dotenvContent }),
  applyEnvDiff: (serverId: string, appId: string, items: EnvDiffItem[]) =>
    invoke<EnvVar[]>('apply_env_diff', { serverId, appId, items }),

  // ---- Local Repo Discovery & Git Checkout Deploy ----
  discoverLocalRepos: (extraRoots?: string[]) =>
    invoke<DiscoveredRepo[]>('discover_local_repos', { extraRoots: extraRoots ?? null }),
  getDefaultScanRoots: () => invoke<string[]>('get_default_scan_roots'),
  inspectLocalGit: (path: string) => invoke<LocalGitStatus>('inspect_local_git', { path }),
  inspectLocalGitDiff: (path: string) => invoke<LocalGitDiff>('inspect_local_git_diff', { path }),
  cancelLocalBuild: (jobId: string) => invoke<boolean>('cancel_local_build', { jobId }),
  deployLocalGit: (
    serverId: string,
    appId: string,
    path: string,
    dockerfilePath: string | undefined,
    jobId: string | undefined,
    onProgress: (progress: LocalBuildProgress) => void,
  ) => {
    const channel = new Channel<LocalBuildProgress>()
    channel.onmessage = onProgress
    return invoke<Deployment>('deploy_local_git', {
      serverId,
      appId,
      path,
      dockerfilePath: dockerfilePath ?? null,
      jobId: jobId ?? null,
      onProgress: channel,
    })
  },
  deployLocalBinary: (
    serverId: string,
    appId: string,
    binaryPath: string,
    opts: { port?: number; args?: string[]; baseImage?: string },
    jobId: string | undefined,
    onProgress: (progress: LocalBuildProgress) => void,
  ) => {
    const channel = new Channel<LocalBuildProgress>()
    channel.onmessage = onProgress
    return invoke<Deployment>('deploy_local_binary_cmd', {
      serverId,
      appId,
      binaryPath,
      port: opts.port ?? null,
      args: opts.args ?? null,
      baseImage: opts.baseImage ?? null,
      jobId: jobId ?? null,
      onProgress: channel,
    })
  },
  checkLocalBuildEnv: () => invoke<LocalBuildEnv>('check_local_build_env'),
  buildAndDeployLocalGit: (
    serverId: string,
    appId: string,
    path: string,
    dockerfilePath: string | undefined,
    onProgress: (progress: LocalBuildProgress) => void,
    jobId?: string,
  ) => {
    const channel = new Channel<LocalBuildProgress>()
    channel.onmessage = onProgress
    return invoke<LocalBuildDeployResult>('build_and_deploy_local_git', {
      serverId,
      appId,
      path,
      dockerfilePath: dockerfilePath ?? null,
      jobId: jobId ?? null,
      onProgress: channel,
    })
  },
  buildAndDeployGitLocal: (
    serverId: string,
    appId: string,
    gitUrl: string,
    branch: string | undefined,
    localPath: string | undefined,
    dockerfilePath: string | undefined,
    onProgress: (progress: LocalBuildProgress) => void,
    jobId?: string,
  ) => {
    const channel = new Channel<LocalBuildProgress>()
    channel.onmessage = onProgress
    return invoke<LocalBuildDeployResult>('build_and_deploy_git_local_cmd', {
      serverId,
      appId,
      gitUrl,
      branch: branch ?? null,
      localPath: localPath ?? null,
      dockerfilePath: dockerfilePath ?? null,
      jobId: jobId ?? null,
      onProgress: channel,
    })
  },

  // ---- Container Terminal (WS in Rust -> Channel) ----
  openTerminal: (
    serverId: string,
    appId: string,
    sessionId: string,
    cols: number,
    rows: number,
    onFrame: (frame: TerminalFrame) => void,
    service?: string | null,
  ) => {
    const channel = new Channel<TerminalFrame>()
    channel.onmessage = onFrame
    return invoke<void>('open_terminal', {
      serverId,
      appId,
      sessionId,
      cols,
      rows,
      service: service ?? null,
      onFrame: channel,
    })
  },
  writeTerminal: (sessionId: string, data: number[]) =>
    invoke<void>('write_terminal', { sessionId, data }),
  resizeTerminal: (sessionId: string, cols: number, rows: number) =>
    invoke<void>('resize_terminal', { sessionId, cols, rows }),
  closeTerminal: (sessionId: string) => invoke<void>('close_terminal', { sessionId }),

  // ---- Push Events from Rust ConnectionManager ----
  onServerStatus: (
    cb: (payload: {
      server_id: string
      health: ServerHealth
      error?: string | null
      meta?: ServerMeta | null
    }) => void,
  ): Promise<UnlistenFn> => listen('hoplet://server-status', (ev) => cb(ev.payload as never)),
  onServerEvent: (
    cb: (payload: { server_id: string; server_name: string; event: ServerEvent }) => void,
  ): Promise<UnlistenFn> => listen('hoplet://server-event', (ev) => cb(ev.payload as never)),
  onBackupReminderDue: (
    cb: (payload: {
      server_id: string
      server_name: string
      interval_days: number
      last_snapshot_at?: string | null
    }) => void,
  ): Promise<UnlistenFn> => listen('hoplet://backup-reminder-due', (ev) => cb(ev.payload as never)),
  onBackupReminderOpen: (
    cb: (payload: { server_id: string }) => void,
  ): Promise<UnlistenFn> => listen('hoplet://backup-reminder-open', (ev) => cb(ev.payload as never)),
  onApprovalOpen: (
    cb: (payload: { server_id: string; plan_id?: string | null }) => void,
  ): Promise<UnlistenFn> => listen('hoplet://approval-open', (ev) => cb(ev.payload as never)),
  onHopletTomlChanged: (
    cb: (payload: { dir: string; path: string }) => void,
  ): Promise<UnlistenFn> => listen('hoplet://hoplet-toml-changed', (ev) => cb(ev.payload as never)),

  // ---- hoplet.toml v2, Source Detection, Spec Sync, Budget, Secrets & Previews ----
  detectLocalFolder: (path: string) => invoke<DetectReport>('detect_local_folder', { path }),
  readLocalHopletToml: (dir: string) => invoke<LocalHopletTomlState>('read_local_hoplet_toml', { dir }),
  writeLocalHopletToml: (args: {
    dir: string
    content: string
    baseRevision?: number | null
    baseHash?: string | null
    projectId?: string | null
    serverUrl?: string | null
    expectedRawSha256?: string | null
  }) =>
    invoke<LocalHopletTomlState>('write_local_hoplet_toml', {
      dir: args.dir,
      content: args.content,
      baseRevision: args.baseRevision ?? null,
      baseHash: args.baseHash ?? null,
      projectId: args.projectId ?? null,
      serverUrl: args.serverUrl ?? null,
      expectedRawSha256: args.expectedRawSha256 ?? null,
    }),
  patchLocalHopletToml: (args: {
    dir: string
    changes: SpecChange[]
    baseRevision?: number | null
    baseHash?: string | null
    projectId?: string | null
    serverUrl?: string | null
    expectedRawSha256?: string | null
  }) =>
    invoke<LocalHopletTomlPatchResult>('patch_local_hoplet_toml', {
      dir: args.dir,
      changes: args.changes,
      baseRevision: args.baseRevision ?? null,
      baseHash: args.baseHash ?? null,
      projectId: args.projectId ?? null,
      serverUrl: args.serverUrl ?? null,
      expectedRawSha256: args.expectedRawSha256 ?? null,
    }),
  startHopletTomlWatch: (dir: string) => invoke<void>('start_hoplet_toml_watch', { dir }),

  getProjectSpec: (serverId: string, projectId: string) =>
    invoke<SpecHead>('get_project_spec', { serverId, projectId }),
  listSpecRevisions: (serverId: string, projectId: string, hash?: string | null) =>
    invoke<SpecRevisionSummary[]>('list_spec_revisions', {
      serverId,
      projectId,
      hash: hash ?? null,
    }),
  getSpecRevision: (serverId: string, projectId: string, revision: number) =>
    invoke<SpecRevisionDetail>('get_spec_revision', { serverId, projectId, revision }),
  planProjectSpec: (serverId: string, projectId: string, req: SpecPlanRequest) =>
    invoke<SpecPlanOutcome>('plan_project_spec', { serverId, projectId, req }),
  mergeProjectSpec: (serverId: string, projectId: string, req: SpecMergeRequest) =>
    invoke<SpecMergeResponse>('merge_project_spec', { serverId, projectId, req }),
  applyProjectSpec: (serverId: string, projectId: string, req: SpecApplyRequest) =>
    invoke<SpecApplyOutcome>('apply_project_spec', { serverId, projectId, req }),
  listSpecPlans: (serverId: string, projectId: string) =>
    invoke<SpecPlan[]>('list_spec_plans', { serverId, projectId }),
  approveSpecPlan: (serverId: string, projectId: string, planId: string) =>
    invoke<SpecPlan>('approve_spec_plan', { serverId, projectId, planId }),
  approveAndApplySpecPlan: (
    serverId: string,
    projectId: string,
    planId: string,
    acknowledgeWarnings = false,
  ) =>
    invoke<SpecApplyOutcome>('approve_and_apply_spec_plan', {
      serverId,
      projectId,
      planId,
      acknowledgeWarnings,
    }),
  rejectSpecPlan: (serverId: string, projectId: string, planId: string, reason?: string | null) =>
    invoke<SpecPlan>('reject_spec_plan', {
      serverId,
      projectId,
      planId,
      reason: reason ?? null,
    }),
  getProjectDrift: (
    serverId: string,
    projectId: string,
    baseRevision?: number | null,
    localDir?: string | null,
  ) =>
    invoke<DriftReport>('get_project_drift', {
      serverId,
      projectId,
      baseRevision: baseRevision ?? null,
      localDir: localDir ?? null,
    }),

  getSystemBudget: (serverId: string) => invoke<BudgetReport>('get_system_budget', { serverId }),
  getMcpPolicy: (serverId: string) => invoke<McpPolicySetting>('get_mcp_policy', { serverId }),
  setMcpPolicy: (serverId: string, policy: 'allow' | 'approval' | 'deny') =>
    invoke<McpPolicySetting>('set_mcp_policy', { serverId, policy }),
  getRemoteMcp: (serverId: string) =>
    invoke<RemoteMcpStatus | null>('get_remote_mcp', { serverId }),
  setRemoteMcp: (serverId: string, enabled: boolean) =>
    invoke<RemoteMcpStatus>('set_remote_mcp', { serverId, enabled }),
  listMcpConnections: (serverId: string) =>
    invoke<McpConnection[]>('list_mcp_connections', { serverId }),
  updateMcpConnection: (serverId: string, id: string, role: Role, scopePolicy?: McpScopePolicy) =>
    invoke<McpConnection>('update_mcp_connection', { serverId, id, role, scopePolicy }),
  revokeMcpConnection: (serverId: string, id: string) =>
    invoke<void>('revoke_mcp_connection', { serverId, id }),
  setDashboardAccess: (serverId: string, access: AccessMode) =>
    invoke<NetworkInfo>('set_dashboard_access', { serverId, access }),
  setDashboardDomain: (
    serverId: string,
    host: string | null,
    tlsMode: 'auto' | 'internal' | 'tailscale' | 'off',
  ) => invoke<NetworkInfo>('set_dashboard_domain', { serverId, host, tlsMode }),

  listProjectSecrets: (serverId: string, projectId: string) =>
    invoke<ProjectSecretMeta[]>('list_project_secrets', { serverId, projectId }),
  putProjectSecret: (serverId: string, projectId: string, name: string, value: string) =>
    invoke<ProjectSecretMeta>('put_project_secret', { serverId, projectId, name, value }),
  deleteProjectSecret: (serverId: string, projectId: string, name: string) =>
    invoke<void>('delete_project_secret', { serverId, projectId, name }),
  revealProjectSecret: (serverId: string, projectId: string, name: string) =>
    invoke<RevealedSecret>('reveal_project_secret', { serverId, projectId, name }),

  listAppPreviews: (serverId: string, appId: string) =>
    invoke<PreviewInfo[]>('list_app_previews', { serverId, appId }),
  createAppPreview: (serverId: string, appId: string, req: CreatePreviewRequest) =>
    invoke<PreviewInfo>('create_app_preview', { serverId, appId, req }),
  extendPreview: (serverId: string, previewId: string, ttlSeconds: number) =>
    invoke<PreviewInfo>('extend_preview', { serverId, previewId, ttlSeconds }),
  deleteAppPreview: (serverId: string, appId: string, name: string) =>
    invoke<void>('delete_app_preview', { serverId, appId, name }),
  wakeApp: (serverId: string, appId: string) => invoke<unknown>('wake_app', { serverId, appId }),

  // ---- Container Adoption (`hoplet adopt`) ----
  listAdoptableContainers: (serverId: string) =>
    invoke<DiscoveredContainer[]>('list_adoptable_containers', { serverId }),
  previewAdopt: (serverId: string, req: AdoptPreviewRequest) =>
    invoke<AdoptPreview>('preview_adopt', { serverId, req }),
  executeAdopt: (serverId: string, req: AdoptExecuteRequest) =>
    invoke<AdoptExecuteResult>('execute_adopt', { serverId, req }),
}
