export const DEFAULT_LOCALE = "en" as const;
export const DEFAULT_LANGUAGE_PREFERENCE = "system" as const;

export const APP_LOCALES = ["en", "es"] as const;
export type AppLocale = (typeof APP_LOCALES)[number];

export const LANGUAGE_PREFERENCES = [
  DEFAULT_LANGUAGE_PREFERENCE,
  ...APP_LOCALES,
] as const;
export type LanguagePreference = (typeof LANGUAGE_PREFERENCES)[number];

export type LocaleDirection = "ltr" | "rtl";

export interface LocaleMetadata {
  readonly id: AppLocale;
  readonly label: string;
  readonly nativeLabel: string;
  readonly direction: LocaleDirection;
}
export const LOCALE_METADATA: Readonly<Record<AppLocale, LocaleMetadata>> =
  Object.freeze({
    en: Object.freeze({
      id: "en",
      label: "English",
      nativeLabel: "English",
      direction: "ltr",
    }),
    es: Object.freeze({
      id: "es",
      label: "Spanish",
      nativeLabel: "Español",
      direction: "ltr",
    }),
  });

/** A language planned for a later release: shown as coming, never selectable, and not an app locale yet. */
export interface PlannedLocale {
  /** The BCP 47 tag the translation will use. */
  readonly id: string;
  /** The English name, with any variant in parentheses so it sorts under the base language. */
  readonly label: string;
  readonly nativeLabel: string;
  readonly direction: LocaleDirection;
  /** A lowercase fragment, written in the language itself, saying it is coming soon; it follows the name in parentheses. */
  readonly comingSoon: string;
  /** A short note, written in the language itself, that it is coming soon, with an apology. */
  readonly comingNotice: string;
}

/** The languages planned after English and Spanish, in their intended order. */
export const PLANNED_LOCALES: readonly PlannedLocale[] = Object.freeze([
  { id: "pt-BR", label: "Portuguese (Brazil)", nativeLabel: "Português (Brasil)", direction: "ltr", comingSoon: "em breve", comingNotice: "Em breve. Peço desculpas pelo inconveniente." },
  { id: "fr", label: "French", nativeLabel: "Français", direction: "ltr", comingSoon: "bientôt disponible", comingNotice: "Bientôt disponible. Veuillez m’excuser pour la gêne occasionnée." },
  { id: "de", label: "German", nativeLabel: "Deutsch", direction: "ltr", comingSoon: "demnächst verfügbar", comingNotice: "Demnächst verfügbar. Ich bitte die Unannehmlichkeiten zu entschuldigen." },
  { id: "it", label: "Italian", nativeLabel: "Italiano", direction: "ltr", comingSoon: "presto disponibile", comingNotice: "Presto disponibile. Mi scuso per il disagio." },
  { id: "ja", label: "Japanese", nativeLabel: "日本語", direction: "ltr", comingSoon: "近日対応予定", comingNotice: "近日対応予定です。ご不便をおかけして申し訳ありません。" },
  { id: "ko", label: "Korean", nativeLabel: "한국어", direction: "ltr", comingSoon: "곧 지원 예정", comingNotice: "곧 지원될 예정입니다. 불편을 드려 죄송합니다." },
  { id: "zh-Hans", label: "Chinese (Simplified)", nativeLabel: "简体中文", direction: "ltr", comingSoon: "即将推出", comingNotice: "即将推出。给您带来不便，敬请谅解。" },
  { id: "ru", label: "Russian", nativeLabel: "Русский", direction: "ltr", comingSoon: "скоро появится", comingNotice: "Скоро появится. Приношу извинения за неудобства." },
  { id: "hi", label: "Hindi", nativeLabel: "हिन्दी", direction: "ltr", comingSoon: "जल्द आ रही है", comingNotice: "जल्द ही आ रही है। असुविधा के लिए मुझे खेद है।" },
  { id: "ar", label: "Arabic", nativeLabel: "العربية", direction: "rtl", comingSoon: "قريبًا", comingNotice: "قريبًا. أعتذر عن الإزعاج." },
  { id: "tr", label: "Turkish", nativeLabel: "Türkçe", direction: "ltr", comingSoon: "çok yakında", comingNotice: "Çok yakında. Verdiğim rahatsızlık için özür dilerim." },
  { id: "id", label: "Indonesian", nativeLabel: "Bahasa Indonesia", direction: "ltr", comingSoon: "segera hadir", comingNotice: "Segera hadir. Mohon maaf atas ketidaknyamanannya." },
  { id: "zh-Hant", label: "Chinese (Traditional)", nativeLabel: "繁體中文", direction: "ltr", comingSoon: "即將推出", comingNotice: "即將推出。造成不便，敬請見諒。" },
  { id: "vi", label: "Vietnamese", nativeLabel: "Tiếng Việt", direction: "ltr", comingSoon: "sắp ra mắt", comingNotice: "Sắp ra mắt. Xin lỗi vì sự bất tiện này." },
  { id: "pl", label: "Polish", nativeLabel: "Polski", direction: "ltr", comingSoon: "już wkrótce", comingNotice: "Już wkrótce. Przepraszam za niedogodności." },
  { id: "uk", label: "Ukrainian", nativeLabel: "Українська", direction: "ltr", comingSoon: "незабаром", comingNotice: "Незабаром. Перепрошую за незручності." },
  { id: "nl", label: "Dutch", nativeLabel: "Nederlands", direction: "ltr", comingSoon: "binnenkort beschikbaar", comingNotice: "Binnenkort beschikbaar. Mijn excuses voor het ongemak." },
  { id: "fa", label: "Persian", nativeLabel: "فارسی", direction: "rtl", comingSoon: "به‌زودی", comingNotice: "به‌زودی. بابت این ناراحتی پوزش می‌خواهم." },
  { id: "th", label: "Thai", nativeLabel: "ไทย", direction: "ltr", comingSoon: "เร็ว ๆ นี้", comingNotice: "เร็ว ๆ นี้ ขออภัยในความไม่สะดวก" },
  { id: "bn", label: "Bengali", nativeLabel: "বাংলা", direction: "ltr", comingSoon: "শীঘ্রই আসছে", comingNotice: "শীঘ্রই আসছে। অসুবিধার জন্য আমি দুঃখিত।" },
  { id: "sv", label: "Swedish", nativeLabel: "Svenska", direction: "ltr", comingSoon: "kommer snart", comingNotice: "Kommer snart. Jag ber om ursäkt för besväret." },
  { id: "cs", label: "Czech", nativeLabel: "Čeština", direction: "ltr", comingSoon: "již brzy", comingNotice: "Již brzy. Omlouvám se za nepříjemnosti." },
  { id: "fil", label: "Filipino", nativeLabel: "Filipino", direction: "ltr", comingSoon: "malapit na", comingNotice: "Malapit na. Paumanhin sa abala." },
  { id: "ur", label: "Urdu", nativeLabel: "اردو", direction: "rtl", comingSoon: "جلد آ رہی ہے", comingNotice: "جلد آ رہی ہے۔ زحمت کے لیے معذرت خواہ ہوں۔" },
  { id: "pt-PT", label: "Portuguese (Portugal)", nativeLabel: "Português (Portugal)", direction: "ltr", comingSoon: "brevemente", comingNotice: "Brevemente. Peço desculpa pelo incómodo." },
  { id: "ca", label: "Catalan", nativeLabel: "Català", direction: "ltr", comingSoon: "aviat disponible", comingNotice: "Aviat disponible. Disculpeu les molèsties." },
  { id: "ro", label: "Romanian", nativeLabel: "Română", direction: "ltr", comingSoon: "în curând", comingNotice: "În curând. Îmi cer scuze pentru inconvenient." },
  { id: "el", label: "Greek", nativeLabel: "Ελληνικά", direction: "ltr", comingSoon: "έρχεται σύντομα", comingNotice: "Έρχεται σύντομα. Ζητώ συγγνώμη για την ταλαιπωρία." },
  { id: "hu", label: "Hungarian", nativeLabel: "Magyar", direction: "ltr", comingSoon: "hamarosan", comingNotice: "Hamarosan. Elnézést kérek a kellemetlenségért." },
  { id: "ms", label: "Malay", nativeLabel: "Bahasa Melayu", direction: "ltr", comingSoon: "akan datang", comingNotice: "Akan datang. Saya mohon maaf atas kesulitan ini." },
  { id: "he", label: "Hebrew", nativeLabel: "עברית", direction: "rtl", comingSoon: "בקרוב", comingNotice: "בקרוב. סליחה על אי הנוחות." },
  { id: "ta", label: "Tamil", nativeLabel: "தமிழ்", direction: "ltr", comingSoon: "விரைவில்", comingNotice: "விரைவில் வருகிறது. சிரமத்திற்கு வருந்துகிறேன்." },
  { id: "mr", label: "Marathi", nativeLabel: "मराठी", direction: "ltr", comingSoon: "लवकरच येत आहे", comingNotice: "लवकरच येत आहे. गैरसोयीबद्दल क्षमस्व." },
  { id: "te", label: "Telugu", nativeLabel: "తెలుగు", direction: "ltr", comingSoon: "త్వరలో వస్తుంది", comingNotice: "త్వరలో వస్తుంది. అసౌకర్యానికి క్షమించండి." },
  { id: "yue", label: "Cantonese", nativeLabel: "廣東話", direction: "ltr", comingSoon: "即將推出", comingNotice: "即將推出。造成不便，敬請原諒。" },
  { id: "gu", label: "Gujarati", nativeLabel: "ગુજરાતી", direction: "ltr", comingSoon: "ટૂંક સમયમાં આવી રહી છે", comingNotice: "ટૂંક સમયમાં આવી રહી છે. અસુવિધા બદલ માફ કરશો." },
  { id: "kn", label: "Kannada", nativeLabel: "ಕನ್ನಡ", direction: "ltr", comingSoon: "ಶೀಘ್ರದಲ್ಲೇ ಬರಲಿದೆ", comingNotice: "ಶೀಘ್ರದಲ್ಲೇ ಬರಲಿದೆ. ಅನಾನುಕೂಲತೆಗಾಗಿ ಕ್ಷಮಿಸಿ." },
  { id: "ml", label: "Malayalam", nativeLabel: "മലയാളം", direction: "ltr", comingSoon: "ഉടൻ വരുന്നു", comingNotice: "ഉടൻ വരുന്നു. അസൗകര്യത്തിന് ക്ഷമിക്കണം." },
  { id: "pa", label: "Punjabi", nativeLabel: "ਪੰਜਾਬੀ", direction: "ltr", comingSoon: "ਜਲਦੀ ਆ ਰਹੀ ਹੈ", comingNotice: "ਜਲਦੀ ਆ ਰਹੀ ਹੈ। ਅਸੁਵਿਧਾ ਲਈ ਮਾਫ਼ ਕਰਨਾ।" },
  { id: "or", label: "Odia", nativeLabel: "ଓଡ଼ିଆ", direction: "ltr", comingSoon: "ଶୀଘ୍ର ଆସୁଛି", comingNotice: "ଶୀଘ୍ର ଆସୁଛି। ଅସୁବିଧା ପାଇଁ କ୍ଷମା କରିବେ।" },
  { id: "as", label: "Assamese", nativeLabel: "অসমীয়া", direction: "ltr", comingSoon: "সোনকালে আহি আছে", comingNotice: "সোনকালে আহি আছে। অসুবিধাৰ বাবে ক্ষমা কৰিব।" },
  { id: "si", label: "Sinhala", nativeLabel: "සිංහල", direction: "ltr", comingSoon: "ළඟදීම", comingNotice: "ළඟදීම පැමිණේ. අපහසුතාවට සමාවන්න." },
  { id: "my", label: "Burmese", nativeLabel: "မြန်မာ", direction: "ltr", comingSoon: "မကြာမီ လာမည်", comingNotice: "မကြာမီ လာမည်။ အဆင်မပြေမှုအတွက် တောင်းပန်ပါသည်။" },
  { id: "km", label: "Khmer", nativeLabel: "ខ្មែរ", direction: "ltr", comingSoon: "មកដល់ឆាប់ៗនេះ", comingNotice: "មកដល់ឆាប់ៗនេះ។ សូមអភ័យទោសចំពោះភាពមិនងាយស្រួល។" },
  { id: "lo", label: "Lao", nativeLabel: "ລາວ", direction: "ltr", comingSoon: "ໄວໆນີ້", comingNotice: "ໄວໆນີ້. ຂໍອະໄພໃນຄວາມບໍ່ສະດວກ." },
  { id: "am", label: "Amharic", nativeLabel: "አማርኛ", direction: "ltr", comingSoon: "በቅርቡ ይመጣል", comingNotice: "በቅርቡ ይመጣል። ለተፈጠረው ችግር ይቅርታ እጠይቃለሁ።" },
  { id: "az", label: "Azerbaijani", nativeLabel: "Azərbaycanca", direction: "ltr", comingSoon: "tezliklə", comingNotice: "Tezliklə. Narahatlığa görə üzr istəyirəm." },
  { id: "uz-Latn", label: "Uzbek (Latin)", nativeLabel: "Oʻzbekcha", direction: "ltr", comingSoon: "tez orada", comingNotice: "Tez orada. Noqulaylik uchun uzr soʻrayman." },
  { id: "uz-Cyrl", label: "Uzbek (Cyrillic)", nativeLabel: "Ўзбекча", direction: "ltr", comingSoon: "тез орада", comingNotice: "Тез орада. Ноқулайлик учун узр сўрайман." },
  { id: "kk", label: "Kazakh", nativeLabel: "Қазақша", direction: "ltr", comingSoon: "жақында", comingNotice: "Жақында. Қолайсыздық үшін кешірім сұраймын." },
  { id: "ky", label: "Kyrgyz", nativeLabel: "Кыргызча", direction: "ltr", comingSoon: "жакында", comingNotice: "Жакында. Ыңгайсыздык үчүн кечирим сурайм." },
  { id: "tg", label: "Tajik", nativeLabel: "Тоҷикӣ", direction: "ltr", comingSoon: "ба зудӣ", comingNotice: "Ба зудӣ. Барои нороҳатӣ узр мехоҳам." },
  { id: "tk", label: "Turkmen", nativeLabel: "Türkmençe", direction: "ltr", comingSoon: "ýakynda", comingNotice: "Ýakynda. Oňaýsyzlyk üçin ötünç soraýaryn." },
  { id: "tt", label: "Tatar", nativeLabel: "Татарча", direction: "ltr", comingSoon: "тиздән", comingNotice: "Тиздән. Уңайсызлыклар өчен гафу үтенәм." },
  { id: "ba", label: "Bashkir", nativeLabel: "Башҡортса", direction: "ltr", comingSoon: "тиҙҙән", comingNotice: "Тиҙҙән. Уңайһыҙлыҡтар өсөн ғәфү үтенәм." },
  { id: "mn", label: "Mongolian", nativeLabel: "Монгол", direction: "ltr", comingSoon: "удахгүй", comingNotice: "Удахгүй. Таагүй байдал үүсгэсэнд уучлаарай." },
  { id: "kmr", label: "Kurdish (Kurmanji)", nativeLabel: "Kurmancî", direction: "ltr", comingSoon: "di demeke nêzîk de", comingNotice: "Di demeke nêzîk de. Ji bo nerehetiyê li min biborin." },
  { id: "ckb", label: "Kurdish (Sorani)", nativeLabel: "کوردیی ناوەندی", direction: "rtl", comingSoon: "بەم زووانە", comingNotice: "بەم زووانە. داوای لێبوردن دەکەم بۆ ئەم ناڕەحەتییە." },
  { id: "hy", label: "Armenian", nativeLabel: "Հայերեն", direction: "ltr", comingSoon: "շուտով", comingNotice: "Շուտով։ Ներողություն եմ խնդրում անհարմարության համար։" },
  { id: "ka", label: "Georgian", nativeLabel: "ქართული", direction: "ltr", comingSoon: "მალე", comingNotice: "მალე. ბოდიშს გიხდით შეფერხებისთვის." },
  { id: "da", label: "Danish", nativeLabel: "Dansk", direction: "ltr", comingSoon: "kommer snart", comingNotice: "Kommer snart. Jeg beklager ulejligheden." },
  { id: "nb", label: "Norwegian (Bokmål)", nativeLabel: "Norsk bokmål", direction: "ltr", comingSoon: "kommer snart", comingNotice: "Kommer snart. Jeg beklager ulempen." },
  { id: "nn", label: "Norwegian (Nynorsk)", nativeLabel: "Norsk nynorsk", direction: "ltr", comingSoon: "kjem snart", comingNotice: "Kjem snart. Eg orsakar ulempa." },
  { id: "fi", label: "Finnish", nativeLabel: "Suomi", direction: "ltr", comingSoon: "tulossa pian", comingNotice: "Tulossa pian. Pahoittelen vaivaa." },
  { id: "is", label: "Icelandic", nativeLabel: "Íslenska", direction: "ltr", comingSoon: "væntanlegt fljótlega", comingNotice: "Væntanlegt fljótlega. Ég biðst afsökunar á óþægindunum." },
  { id: "et", label: "Estonian", nativeLabel: "Eesti", direction: "ltr", comingSoon: "peagi tulekul", comingNotice: "Peagi tulekul. Vabandan ebamugavuste pärast." },
  { id: "lv", label: "Latvian", nativeLabel: "Latviešu", direction: "ltr", comingSoon: "drīzumā", comingNotice: "Drīzumā. Atvainojos par sagādātajām neērtībām." },
  { id: "lt", label: "Lithuanian", nativeLabel: "Lietuvių", direction: "ltr", comingSoon: "jau greitai", comingNotice: "Jau greitai. Atsiprašau už nepatogumus." },
  { id: "sk", label: "Slovak", nativeLabel: "Slovenčina", direction: "ltr", comingSoon: "už čoskoro", comingNotice: "Už čoskoro. Ospravedlňujem sa za nepríjemnosti." },
  { id: "sl", label: "Slovenian", nativeLabel: "Slovenščina", direction: "ltr", comingSoon: "kmalu", comingNotice: "Kmalu. Opravičujem se za nevšečnosti." },
  { id: "hr", label: "Croatian", nativeLabel: "Hrvatski", direction: "ltr", comingSoon: "uskoro", comingNotice: "Uskoro. Ispričavam se zbog neugodnosti." },
  { id: "bs", label: "Bosnian", nativeLabel: "Bosanski", direction: "ltr", comingSoon: "uskoro", comingNotice: "Uskoro. Izvinjavam se zbog neugodnosti." },
  { id: "sr-Cyrl", label: "Serbian (Cyrillic)", nativeLabel: "Српски", direction: "ltr", comingSoon: "ускоро", comingNotice: "Ускоро. Извињавам се због непријатности." },
  { id: "sr-Latn", label: "Serbian (Latin)", nativeLabel: "Srpski", direction: "ltr", comingSoon: "uskoro", comingNotice: "Uskoro. Izvinjavam se zbog neprijatnosti." },
  { id: "bg", label: "Bulgarian", nativeLabel: "Български", direction: "ltr", comingSoon: "очаквайте скоро", comingNotice: "Очаквайте скоро. Извинявам се за неудобството." },
  { id: "mk", label: "Macedonian", nativeLabel: "Македонски", direction: "ltr", comingSoon: "наскоро", comingNotice: "Наскоро. Се извинувам за непријатностите." },
  { id: "be", label: "Belarusian", nativeLabel: "Беларуская", direction: "ltr", comingSoon: "неўзабаве", comingNotice: "Неўзабаве. Прашу прабачэння за нязручнасці." },
  { id: "sq", label: "Albanian", nativeLabel: "Shqip", direction: "ltr", comingSoon: "së shpejti", comingNotice: "Së shpejti. Kërkoj ndjesë për shqetësimin." },
  { id: "af", label: "Afrikaans", nativeLabel: "Afrikaans", direction: "ltr", comingSoon: "binnekort beskikbaar", comingNotice: "Binnekort beskikbaar. Ek vra om verskoning vir die ongerief." },
]);

const APP_LOCALE_SET = new Set<string>(APP_LOCALES);
const LANGUAGE_PREFERENCE_SET = new Set<string>(LANGUAGE_PREFERENCES);

export function isAppLocale(value: unknown): value is AppLocale {
  return typeof value === "string" && APP_LOCALE_SET.has(value);
}

export function isLanguagePreference(value: unknown): value is LanguagePreference {
  return typeof value === "string" && LANGUAGE_PREFERENCE_SET.has(value);
}

export function parseLanguagePreference(value: unknown): LanguagePreference {
  return isLanguagePreference(value) ? value : DEFAULT_LANGUAGE_PREFERENCE;
}

function canonicalizeLocale(value: string): string | null {
  const trimmed = value.trim();
  if (trimmed.length === 0) return null;

  try {
    return Intl.getCanonicalLocales(trimmed)[0] ?? null;
  } catch {
    return trimmed;
  }
}

function normalizeLocaleKey(locale: string): string {
  return locale.toLowerCase();
}

function baseLanguage(locale: string): string {
  return normalizeLocaleKey(locale).split("-")[0] ?? "";
}

/** The app locale one system locale matches, exactly or by its base language, or null when none does. */
export function matchAppLocale(candidate: string): AppLocale | null {
  const canonical = canonicalizeLocale(candidate);
  if (!canonical) return null;

  const normalized = normalizeLocaleKey(canonical);
  if (isAppLocale(normalized)) return normalized;

  const base = baseLanguage(canonical);
  return isAppLocale(base) ? base : null;
}

export function resolveLocaleFromCandidates(
  candidates: readonly string[],
): AppLocale {
  for (const candidate of candidates) {
    const match = matchAppLocale(candidate);
    if (match) return match;
  }

  return DEFAULT_LOCALE;
}

export function resolveLanguagePreference(
  preference: LanguagePreference,
  systemLocales: readonly string[],
): AppLocale {
  if (preference !== DEFAULT_LANGUAGE_PREFERENCE) {
    return resolveLocaleFromCandidates([preference]);
  }
  return resolveLocaleFromCandidates(systemLocales);
}

export function localeDirection(locale: AppLocale): LocaleDirection {
  return LOCALE_METADATA[locale].direction;
}
