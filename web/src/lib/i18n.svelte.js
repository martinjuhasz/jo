import de from '../locales/de.js';
import en from '../locales/en.js';

/** Every language of the web app, with its own name for the language switch. English is the fallback. */
export const languages = { en: 'English', de: 'Deutsch' };
const dictionaries = { en, de };
const STORE_KEY = 'jo-locale';

function browserTags() {
  return navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language || 'en'];
}

function saved() {
  try {
    const v = localStorage.getItem(STORE_KEY);
    return dictionaries[v] ? v : null;
  } catch {
    return null;
  }
}

function detect() {
  for (const tag of browserTags()) {
    const base = tag.toLowerCase().split('-')[0];
    if (dictionaries[base]) return base;
  }
  return 'en';
}

export const i18n = $state({
  /** The language chosen in the settings, or null to follow the browser. */
  choice: saved(),
  locale: saved() || detect(),
});

export function setLanguage(choice) {
  i18n.choice = dictionaries[choice] ? choice : null;
  i18n.locale = i18n.choice || detect();
  try {
    if (i18n.choice) localStorage.setItem(STORE_KEY, i18n.choice);
    else localStorage.removeItem(STORE_KEY);
  } catch {}
}

/**
 * The tag for dates and numbers: the browser's regional variant of the active language when it has one
 * (en-GB, de-AT), so the clock follows the region and the words follow the language.
 */
export function formatLocale() {
  return browserTags().find((tag) => tag.toLowerCase().split('-')[0] === i18n.locale) || i18n.locale;
}

/** Translates `key`, filling `{name}` placeholders from `params`. Plurals are picked by `params.count`. */
export function t(key, params) {
  let msg = dictionaries[i18n.locale][key] ?? en[key] ?? key;
  if (typeof msg === 'object') msg = msg[new Intl.PluralRules(i18n.locale).select(params.count)] ?? msg.other;
  return params ? msg.replace(/\{(\w+)\}/g, (_, name) => params[name] ?? '') : msg;
}
