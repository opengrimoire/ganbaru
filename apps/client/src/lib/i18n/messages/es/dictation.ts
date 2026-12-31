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
  languages: {
    label: "Idiomas del dictado",
    description: "Idiomas que el dictado reconoce mientras hablas",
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
