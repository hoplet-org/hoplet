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
    'Hoplet is a lightweight deploy platform for your own Linux server. Push to Git or run hoplet up, and it builds your app, sets up HTTPS and keeps it running.',
  url: 'https://hoplet.sauravcodes.in',
  repo: GITHUB_REPO,
  repository: GITHUB_URL,
};
