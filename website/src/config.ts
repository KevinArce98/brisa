const repoUrl = 'https://github.com/KevinArce98/brisa';
const version = '0.6.0';
const betaVersion = '1.0.0-beta.1';

export const app = {
  name: 'Brisa',
  version,
  sizeMB: 6.4,
  minMacOS: '13',
  repoUrl,
  licenseUrl: `${repoUrl}/blob/main/LICENSE`,
  license: 'GPLv3',
  downloadUrl: `${repoUrl}/releases/download/v${version}/Brisa-${version}.dmg`,
  betaVersion,
  betaUrl: `${repoUrl}/releases/tag/v${betaVersion}`,
  author: 'Kevin Arias',
  authorUrl: 'https://www.kevinarias.dev',
  year: 2026,
};
