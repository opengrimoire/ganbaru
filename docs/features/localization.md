# Localization

**Partial.** All normal app chrome and main feature surfaces use a typed message catalog. English is the canonical catalog and Spanish is the first translation. A missing translation falls back to English per message key, so the app stays usable while catalogs grow.

## Planned languages

Planned translations, in order: Brazilian Portuguese, French, German, Italian, Japanese, Korean, Simplified Chinese, Russian, Hindi, Arabic (the first right-to-left locale), Turkish, Indonesian, Traditional Chinese, Vietnamese, Polish, Ukrainian, Dutch, Persian, Thai, Bengali, Swedish, Czech, Filipino, Urdu, European Portuguese, Catalan, Romanian, Greek, Hungarian, Malay, Hebrew, Tamil, Marathi, Telugu, Cantonese, Gujarati, Kannada, Malayalam, Punjabi, Odia, Assamese, Sinhala, Burmese, Khmer, Lao, Amharic, Azerbaijani, Uzbek (Latin and Cyrillic), Kazakh, Kyrgyz, Tajik, Turkmen, Tatar, Bashkir, Mongolian, Kurdish (Kurmanji and Sorani), Armenian, Georgian, Danish, Norwegian (Bokmål and Nynorsk), Finnish, Icelandic, Estonian, Latvian, Lithuanian, Slovak, Slovenian, Croatian, Bosnian, Serbian (Cyrillic and Latin), Bulgarian, Macedonian, Belarusian, Albanian, and Afrikaans. They cover every language that dictation hears.

The welcome language screen and the Appearance language selector list them dimmed after the available languages. Touching one, or hovering it in the selector, shows in that language that it is coming soon. A planned language cannot be chosen until its catalog ships.

## Language preference

The preference is `system`, `en`, or `es`. It is the portable vault preference `preferences.language`, edited in Appearance settings.

- `system` resolves from the operating system or browser language list: exact supported matches first, then the base language (`es-MX` resolves to `es`), then English.
- An invalid stored value reads as `system`, so a bad value does not fail every boot.
- Normalization happens only at read, so devices never race to write the same correction.

## Language selectors

Selectors serve someone who looks for their language even when they cannot read the current UI.

- Explicit languages always show their autonym (`English`, `Español`) and are never translated into the current UI language.
- Non-language options are localized. The system option shows the resolved language in parentheses, such as `System language (Español)`.
- The welcome language screen and the Appearance selector name each language in English with its autonym beside or below it, so the alphabetical order (after the system option) is the same in every UI language. The welcome screen keeps every name left-aligned, right-to-left autonyms included.
- Search matches the autonym, the name in the current UI language, locale IDs, and useful aliases, so both `Spanish` and `Español` find Spanish.

## Before a vault exists

First run opens on a dedicated language screen. It is the only place to choose a language before a vault exists. The screen lists, in order:

1. Following the system, with the language it resolves to. When the system prefers a planned language, the option names it as coming soon in its own words.
2. Every app language.
3. The planned languages, dimmed.

With no vault yet, the app applies the choice at once without persisting it and keeps it as a temporary setup preference. After the user creates or imports a vault, the app copies it into `preferences.language` and clears the temporary value. Boot reads this temporary value before mounting, so no screen paints in the wrong language during the handoff.

## Runtime behavior

Platform bootstraps resolve and load the selected catalog before they mount the shell. English is always resident. Every other catalog is a separate lazily loaded chunk.

Language changes are atomic. The preference, active catalog, resolved locale, document `lang` and `dir`, and persisted value change together, only after the catalog loads.

- A failed load keeps the previous language and can be retried.
- A slower obsolete load never replaces a newer choice.
- System language changes follow the same path.

Text direction is part of locale metadata, so right-to-left support has a defined entry point. Current locales are all left-to-right.

English is typed as the canonical catalog shape, and other catalogs must partially satisfy it. Adding an English key therefore defines the key space for every translation.

## Formatting

User-facing dates, times, numbers, plurals, relative minutes, and lists use the locale-aware helpers in `apps/client/src/lib/i18n/formatters.ts`. Do not hardcode `"en"` or `"en-US"` in UI formatting. The exceptions are external standards, stable interchange formats, and deliberate parsers.

- Date labels that open with a day or month name start with a capital letter, even where the locale writes them in lowercase (Spanish "Sáb, 7 nov", "Noviembre de 2026"). Lowercase reads as broken in headings and buttons.
- Spanish full dates join the weekday without a comma ("Viernes 6 de noviembre de 2026").

Storage and interoperability stay canonical and untranslated:

- Calendar instants stay UTC ISO 8601; all-day values stay floating dates.
- SQLite and config keys stay stable English identifiers.
- iCalendar import and export use standards-defined values.
- Benchmark markdown for [performance results](../performance/results.md) stays in English, so recorded rows stay comparable.

## Translation scope

Settings, title bar, Calendar, Pomodoro, Music, distraction blocker, theme editor, diagnostics, and benchmark overlays all use catalog keys or feature-local helpers. Internal IDs, CSS tokens, config keys, SQL columns, generated benchmark output, and tests can stay English when users never see them. When the UI shows an internal English value, localize it at the render boundary and keep the stored identity.

Errors that a person can see also come from the catalog:

- The frontend maps a structured error code or reason to its message.
- Otherwise it shows a localized message that names the failed action.
- Backend error text is never the primary message. It appears only as secondary technical detail, such as copyable text.
- Errors that the frontend raises itself carry catalog text through `LocalizedError`.
- Logs, provider stderr, and the diagnostics and benchmark panels are developer detail and stay untranslated.

Shared confirmation dialogs add localized Escape and Enter hints at render time. Feature catalogs provide only action text, so translations never repeat shortcut wording. A custom confirmation surface must render the same hints and keys.

## Adding a locale

1. Add the locale to `APP_LOCALES` and `LOCALE_METADATA` in `apps/client/src/lib/i18n/locales.ts`. The language preference list and setup selector options derive from these.
2. Add the catalog under `apps/client/src/lib/i18n/messages/`.
3. Register its lazy importer in `apps/client/src/lib/i18n/catalog-loader.ts`.
4. Add or update tests for locale resolution, fallback, setup search aliases, and locale-specific formatting.
5. Review app surfaces for hardcoded user-facing text.
