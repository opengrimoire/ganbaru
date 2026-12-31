import type { MessageShape } from "../types";
import type { dictationShortcut as enDictationShortcut } from "../en/dictation-shortcut";

export const dictationShortcut = {
  configurationHeading: "Configuración",
  label: "Dictar en cualquier aplicación",
  description: "Púlsalo con el cursor en un texto para empezar o parar",
  manualDescription: "Asigna un atajo de teclado a este comando en los ajustes de tu sistema",
  change: (shortcut: string) => `Cambiar atajo, ahora ${shortcut}`,
  recording: "Pulsa el nuevo atajo",
  space: "Espacio",
  taken: (shortcut: string) => `${shortcut} ya está en uso`,
  readFailed: "No se pudo leer el atajo de dictado",
  saveFailed: "No se pudo guardar el atajo de dictado",
  anywhere: {
    title: "Dictado",
    listening: "Escuchando, Esc para parar",
    secret: "El dictado no escribe en campos de contraseña",
  },
} as const satisfies MessageShape<typeof enDictationShortcut>;
