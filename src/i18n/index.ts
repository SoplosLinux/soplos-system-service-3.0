import { register, init, getLocaleFromNavigator, locale as currentLocale } from "svelte-i18n";

export const SUPPORTED_LOCALES = ["en", "es", "de", "fr", "it", "pt", "ro", "ru"] as const;
export type SupportedLocale = (typeof SUPPORTED_LOCALES)[number];

export const LOCALE_NAMES: Record<SupportedLocale, string> = {
  en: "English",
  es: "Español",
  de: "Deutsch",
  fr: "Français",
  it: "Italiano",
  pt: "Português",
  ro: "Română",
  ru: "Русский",
};

for (const code of SUPPORTED_LOCALES) {
  register(code, () => import(`./locales/${code}.json`));
}

const STORAGE_KEY = "soplos-system-service-locale";

const isSupported = (value: string | null | undefined): value is SupportedLocale =>
  !!value && (SUPPORTED_LOCALES as readonly string[]).includes(value);

// A manual pick wins; otherwise the desktop's language, reduced to its base
// ("pt-BR" -> "pt"); otherwise English.
function initialLocale(): SupportedLocale {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (isSupported(stored)) return stored;
  } catch {
    // Blocked storage: fall through.
  }
  const base = getLocaleFromNavigator()?.split("-")[0];
  return isSupported(base) ? base : "en";
}

export function setLocale(value: SupportedLocale) {
  try {
    localStorage.setItem(STORAGE_KEY, value);
  } catch {
    // Blocked storage: the choice still applies for this session.
  }
  currentLocale.set(value);
}

export const i18nReady = Promise.resolve(init({ fallbackLocale: "en", initialLocale: initialLocale() }));
