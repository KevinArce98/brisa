import { es, type Dictionary } from './es';
import { en } from './en';
import { ptBR } from './pt-br';
import { fr } from './fr';
import { de } from './de';
import { it } from './it';
import { ja } from './ja';
import { zhHans } from './zh-hans';
import { ko } from './ko';

export const locales = [
  { code: 'es', path: '/', label: 'ES', name: 'Español', og: 'es_ES' },
  { code: 'en', path: '/en/', label: 'EN', name: 'English', og: 'en_US' },
  { code: 'pt-BR', path: '/pt-br/', label: 'PT', name: 'Português (Brasil)', og: 'pt_BR' },
  { code: 'fr', path: '/fr/', label: 'FR', name: 'Français', og: 'fr_FR' },
  { code: 'de', path: '/de/', label: 'DE', name: 'Deutsch', og: 'de_DE' },
  { code: 'it', path: '/it/', label: 'IT', name: 'Italiano', og: 'it_IT' },
  { code: 'ja', path: '/ja/', label: 'JA', name: '日本語', og: 'ja_JP' },
  { code: 'zh-Hans', path: '/zh-hans/', label: 'ZH', name: '简体中文', og: 'zh_CN' },
  { code: 'ko', path: '/ko/', label: 'KO', name: '한국어', og: 'ko_KR' },
] as const;

export type Locale = (typeof locales)[number]['code'];
export type LocaleInfo = (typeof locales)[number];

export const dictionaries: Record<Locale, Dictionary> = { es, en, 'pt-BR': ptBR, fr, de, it, ja, 'zh-Hans': zhHans, ko };

export function localeOf(lang: string): LocaleInfo {
  return locales.find((locale) => locale.code === lang) ?? locales[0];
}

export type { Dictionary };
