import { defineConfig, fontProviders } from 'astro/config';
import sitemap from '@astrojs/sitemap';

const site = process.env.SITE_URL;

export default defineConfig({
  site,
  integrations: site ? [sitemap({ i18n: { defaultLocale: 'es', locales: { es: 'es', en: 'en', 'pt-br': 'pt-BR', fr: 'fr', de: 'de', it: 'it', ja: 'ja', 'zh-hans': 'zh-Hans', ko: 'ko' } } })] : [],
  i18n: {
    defaultLocale: 'es',
    locales: ['es', 'en', { path: 'pt-br', codes: ['pt-BR'] }, 'fr', 'de', 'it', 'ja', { path: 'zh-hans', codes: ['zh-Hans'] }, 'ko'],
    routing: { prefixDefaultLocale: false },
  },
  build: { format: 'preserve' },
  trailingSlash: 'always',
  prefetch: { prefetchAll: true, defaultStrategy: 'hover' },
  fonts: [
    {
      provider: fontProviders.fontsource(),
      name: 'Anybody',
      cssVariable: '--font-anybody',
      weights: ['100 900'],
      styles: ['normal'],
      subsets: ['latin'],
      fallbacks: ['Arial Narrow', 'sans-serif'],
    },
    {
      provider: fontProviders.fontsource(),
      name: 'Schibsted Grotesk',
      cssVariable: '--font-schibsted',
      weights: ['400 900'],
      styles: ['normal'],
      subsets: ['latin'],
      fallbacks: ['Helvetica Neue', 'sans-serif'],
    },
    {
      provider: fontProviders.fontsource(),
      name: 'DM Mono',
      cssVariable: '--font-dm-mono',
      weights: [400, 500],
      styles: ['normal'],
      subsets: ['latin'],
      fallbacks: ['ui-monospace', 'Menlo', 'monospace'],
    },
  ],
});
