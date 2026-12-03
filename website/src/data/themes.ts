export interface Theme {
  id: string;
  name: string;
  background: string;
  foreground: string;
  cursor: string;
  selection: string;
  ansi: string[];
}

export const themes: Theme[] = [
  {
    id: 'bruma',
    name: 'Bruma',
    background: '#12161b',
    foreground: '#d6dde6',
    cursor: '#8fd0ea',
    selection: '#26384a',
    ansi: [
      '#1b2129', '#ef8a80', '#8fdcc0', '#e6c07a', '#7fb0ea', '#b9a6ec', '#8fd0ea', '#b8c3d1',
      '#556171', '#f5a59d', '#a9e8d1', '#f0d29b', '#9dc4f2', '#ccbdf3', '#abdef2', '#eef2f7',
    ],
  },
  {
    id: 'tinta',
    name: 'Tinta',
    background: '#17140f',
    foreground: '#e8e0d0',
    cursor: '#e3b061',
    selection: '#3a3122',
    ansi: [
      '#221e17', '#d9694f', '#a3b88f', '#e3b061', '#8aa4b8', '#c49ab0', '#dcb26a', '#c9bfa9',
      '#5f574a', '#e58a74', '#b8cba6', '#edc584', '#a5bccd', '#d6b3c5', '#e8c98f', '#f4eee2',
    ],
  },
  {
    id: 'grafito',
    name: 'Grafito',
    background: '#111111',
    foreground: '#cfcfcf',
    cursor: '#ff7a45',
    selection: '#333333',
    ansi: [
      '#1c1c1c', '#e5484d', '#ff7a45', '#d4a85a', '#8f8f8f', '#b0b0b0', '#f2f2f2', '#9a9a9a',
      '#555555', '#f2777a', '#ff9a70', '#e3c07f', '#b5b5b5', '#cfcfcf', '#ffffff', '#ffffff',
    ],
  },
  {
    id: 'papel',
    name: 'Papel',
    background: '#f5f1e8',
    foreground: '#2c2a26',
    cursor: '#b4532a',
    selection: '#e2d9c5',
    ansi: [
      '#2c2a26', '#c0392b', '#3d6b5c', '#b8860b', '#36648b', '#8a4f7d', '#b4532a', '#6b655a',
      '#a39b8b', '#d4513f', '#4f8573', '#cf9a1b', '#4a7ba6', '#a3639a', '#c96a3f', '#1a1917',
    ],
  },
];

export const themeCss = themes
  .map((theme, index) => {
    const selector = index === 0 ? `:root,[data-theme="${theme.id}"]` : `[data-theme="${theme.id}"]`;
    const ansi = theme.ansi.map((color, slot) => `--c${slot}:${color}`).join(';');
    const scheme = theme.id === 'papel' ? 'light' : 'dark';
    return `${selector}{color-scheme:${scheme};--bg:${theme.background};--fg:${theme.foreground};--cursor:${theme.cursor};--sel:${theme.selection};${ansi}}`;
  })
  .join('');
