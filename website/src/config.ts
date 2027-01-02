const repoUrl = 'https://github.com/KevinArce98/brisa';
const version = '1.2.1';
const asset = (suffix: string) => `${repoUrl}/releases/download/v${version}/Brisa-${version}${suffix}`;

export type Platform = 'macos' | 'windows' | 'linux';

export interface Download {
  id: Platform;
  name: string;
  since?: string;
  sizeMB: number;
  details?: string[];
  url: string;
}

const mac = { id: 'macos', name: 'macOS', since: '13+', sizeMB: 11, url: asset('.dmg') } satisfies Download;

const downloads: Download[] = [
  mac,
  { id: 'windows', name: 'Windows', since: '10+', sizeMB: 6, details: ['x64', 'ZIP'], url: asset('-windows-x86_64.zip') },
  { id: 'linux', name: 'Linux', sizeMB: 8, details: ['x64', 'glibc 2.35+'], url: asset('-linux-x86_64.tar.gz') },
];

export const app = {
  name: 'Brisa',
  version,
  sizeMB: mac.sizeMB,
  minMacOS: '13',
  repoUrl,
  licenseUrl: `${repoUrl}/blob/main/LICENSE`,
  license: 'GPLv3',
  downloadUrl: mac.url,
  downloads,
  author: 'Kevin Arias',
  authorUrl: 'https://www.kevinarias.dev',
  year: 2026,
};
