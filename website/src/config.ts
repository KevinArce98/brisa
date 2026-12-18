const repoUrl = 'https://github.com/KevinArce98/brisa';
const version = '1.2.0';

export const app = {
  name: 'Brisa',
  version,
  sizeMB: 11,
  minMacOS: '13',
  repoUrl,
  licenseUrl: `${repoUrl}/blob/main/LICENSE`,
  license: 'GPLv3',
  downloadUrl: `${repoUrl}/releases/download/v${version}/Brisa-${version}.dmg`,
  releaseUrl: `${repoUrl}/releases/tag/v${version}`,
  author: 'Kevin Arias',
  authorUrl: 'https://www.kevinarias.dev',
  year: 2026,
};
