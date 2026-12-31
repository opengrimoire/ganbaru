import { pluralCategory } from "$lib/i18n/formatters";
import type { MessageShape } from "../types";
import type { dictation as enDictation } from "../en/dictation";

export const dictation = {
  start: "Dictar",
  stop: "Dejar de dictar",
  listening: "Escuchando",
  language: "Idioma del dictado",
  automaticLanguage: "Automático",
  automaticLanguageShort: "AUTO",
  automaticLanguageHelp: "Recomendado solo si cambias de idioma constantemente",
  defaultLanguage: {
    description: "Idioma en el que empieza cada dictado",
    display: "Igual que el idioma de la interfaz",
  },
  languages: {
    label: "Idiomas de dictado activados",
    description: "Idiomas que puedes elegir o que se detectan",
    count: (count: number) => pluralCategory("es", count) === "one" ? "1 idioma" : `${count} idiomas`,
    search: "Buscar idiomas",
    none: "No se encontraron idiomas",
    included: "Siempre incluido",
    downloading: (language: string) => `Descargando ${language}`,
    failed: (language: string) => `No se pudo descargar ${language}`,
  },
  noSound: "No llega sonido de este micrófono",
  failure: {
    unavailable: "El dictado no está disponible en este dispositivo",
    denied: "Permite el acceso al micrófono para dictar",
    noText: "Coloca el cursor en un texto para dictar",
    noMicrophone: "No se encontró ningún micrófono",
    microphoneLost: "Se desconectó el micrófono",
    recordingUnavailable: "La grabación no está en este dispositivo",
    failed: "El dictado se detuvo por un error",
  },
} as const satisfies MessageShape<typeof enDictation>;
