const version = '0.0.1';
const bundle = `hoplet-${version}-x86_64-linux`;

export const site = {
  name: 'Hoplet',
  version,
  publishedRelease: false,
  sourceInstallHref: '/docs/installation/#build-and-install-from-source',
  claimServerHref: '/docs/quickstart/#claim-the-server-and-create-the-owner-account',
  cloneAndPackageCommand:
    'git clone https://github.com/ksaurav24/hoplet.git && cd hoplet && scripts/package.sh',
  uploadBundleCommand:
    `scp dist/${bundle}.tar.gz dist/${bundle}.tar.gz.sha256 you@your-server:`,
  serverInstallCommand:
    `sha256sum -c ${bundle}.tar.gz.sha256 && tar xzf ${bundle}.tar.gz && cd ${bundle} && sudo ./install.sh`,
  title: 'Hoplet | Deploy apps and databases on your own Linux server',
  tagline: 'Deploy to your own server, light and fast.',
  description:
    'Hoplet is a lightweight deploy platform for your own Linux server. Push to Git or run hoplet up, and it builds your app, sets up HTTPS and keeps it running.',
  url: 'https://hoplet.sauravcodes.in',
  repo: 'ksaurav24/hoplet',
  repository: 'https://github.com/ksaurav24/hoplet',
};
