const version = '0.1.0';
const bundle = `rig-${version}-x86_64-linux`;

export const site = {
  name: 'Rig',
  version,
  publishedRelease: false,
  sourceInstallHref: '/docs/installation/#build-and-install-from-source',
  claimServerHref: '/docs/quickstart/#claim-the-server-and-create-the-owner-account',
  cloneAndPackageCommand:
    'git clone https://github.com/ksaurav24/rig.git && cd rig && scripts/package.sh',
  uploadBundleCommand:
    `scp dist/${bundle}.tar.gz dist/${bundle}.tar.gz.sha256 you@your-server:`,
  serverInstallCommand:
    `sha256sum -c ${bundle}.tar.gz.sha256 && tar xzf ${bundle}.tar.gz && cd ${bundle} && sudo ./install.sh`,
  title: 'Rig | Deploy apps and databases on your own Linux server',
  tagline: 'Deploy apps on your own Linux server.',
  description:
    'Deploy from Git or run rig up from a folder on your laptop. Rig runs on your Linux server and handles HTTPS and keeps database backups encrypted on disk.',
  url: 'https://rig.sh',
  repo: 'ksaurav24/rig',
  repository: 'https://github.com/ksaurav24/rig',
  license: 'FSL-1.1-ALv2',
};
