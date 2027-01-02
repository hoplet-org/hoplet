import {
  GITHUB_REPO,
  GITHUB_URL,
  SOURCE_CLONE_AND_PACKAGE,
  SOURCE_SERVER_INSTALL,
  SOURCE_UPLOAD_BUNDLE,
  SOURCE_VERSION,
} from '@/lib/downloads';

export const site = {
  name: 'Hoplet',
  version: SOURCE_VERSION,
  sourceInstallHref: '/docs/installation/#build-and-install-from-source',
  claimServerHref: '/docs/quickstart/#claim-the-server-and-create-the-owner-account',
  cloneAndPackageCommand: SOURCE_CLONE_AND_PACKAGE,
  uploadBundleCommand: SOURCE_UPLOAD_BUNDLE,
  serverInstallCommand: SOURCE_SERVER_INSTALL,
  title: 'Hoplet | Deploy apps and databases on your own Linux server',
  tagline: 'Deploy to your own server, light and fast.',
  description:
    'Deploy from Git or a local folder to your Linux server. Manage apps and databases with Hoplet Desktop, the CLI or your coding agent over MCP.',
  url: 'https://hoplet.dev',
  repo: GITHUB_REPO,
  repository: GITHUB_URL,
};
