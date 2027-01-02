# Brisa website

Static site built with Astro. Spanish at `/`; English, Brazilian Portuguese, French, German, Italian, Japanese, Simplified Chinese and Korean at `/en/`, `/pt-br/`, `/fr/`, `/de/`, `/it/`, `/ja/`, `/zh-hans/` and `/ko/`. Each language's text lives in `src/i18n/`, and `locales` in `src/i18n/index.ts` lists them.

```bash
npm install
npm run dev       # http://localhost:4321
npm run build     # type check + static output in dist/
npm run preview
```

## Deploy

Hosted on Cloudflare (Pages, now served as Workers static assets) at https://brisa.kevinarias.dev (custom domain on the `kevinarias.dev` Cloudflare zone), configured in `wrangler.jsonc`. The `workers.dev` URL is turned off so the site has one address.

```bash
CLOUDFLARE_ACCOUNT_ID=<account id> npm run deploy
```

`npm run deploy` builds with `SITE_URL` set to the production URL and uploads `dist/` with Wrangler. The account ID is needed only because the logged-in Cloudflare user has access to more than one account. Change the URL in the `deploy` script and the route in `wrangler.jsonc` if the domain changes.

## Before deploying

- `src/config.ts`: bump `version` and the `sizeMB` of each platform on each release. The download buttons point to the GitHub Release assets `Brisa-<version>.dmg`, `Brisa-<version>-windows-x86_64.zip` and `Brisa-<version>-linux-x86_64.tar.gz` on tag `v<version>`, which `terminal/scripts/build-dmg.sh` and `terminal/scripts/package.sh` already produce. The repository must be public for that link to work without signing in.
- `SITE_URL` enables canonical URLs, `hreflang` links, Open Graph URLs and the sitemap. The `deploy` script sets it.

## Where things live

- `src/i18n/`: all copy, one file per language.
- `src/data/themes.ts`: the four app themes, mirrored from `terminal/src/config.rs`. The site's colors come from here.
- `src/data/benchmarks.json`: benchmark figures shown in the performance section.
- `src/components/`: one component per section, plus the keycap, chord and command palette pieces.
- `src/scripts/site.ts`: keyboard mirroring, shortcuts and theme switching.

## Shortcuts on the site

- `⌘⇧P` opens the command palette.
- `⌘D` and `⌘⇧D` split the panes section.
- `⌘↑` and `⌘↓` jump between sections.
- `1` to `7` switch the benchmark metric while that section is on screen.
