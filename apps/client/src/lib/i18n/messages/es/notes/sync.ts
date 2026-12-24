import type { syncMessages as enSyncMessages } from "../../en/notes/sync";
import type { MessageShape } from "../../types";

export const syncMessages = {
  sync: {
    pageConflicts: (count: number) =>
      count === 1
        ? "1 título de página se editó en más de un dispositivo. Abre la página para elegir qué conservar."
        : `${count} títulos de página se editaron en más de un dispositivo. Abre las páginas para elegir qué conservar.`,
    blockConflicts: (count: number) =>
      count === 1
        ? "1 bloque se editó en dos lugares a la vez. Abre su página para elegir qué conservar."
        : `${count} bloques se editaron en dos lugares a la vez. Abre sus páginas para elegir qué conservar.`,
    propertyConflicts: (count: number) =>
      count === 1
        ? "1 propiedad de base de datos cambió en más de un dispositivo. Se conserva la versión que se muestra ahora."
        : `${count} propiedades de base de datos cambiaron en más de un dispositivo. Se conserva la versión que se muestra ahora.`,
    valueConflicts: (count: number) =>
      count === 1
        ? "1 valor de propiedad se editó en más de un dispositivo. Abre su página para elegir qué conservar."
        : `${count} valores de propiedad se editaron en más de un dispositivo. Abre sus páginas para elegir qué conservar.`,
    templateConflicts: (count: number) =>
      count === 1
        ? "1 plantilla se editó en más de un dispositivo. Se conserva la versión que se muestra ahora."
        : `${count} plantillas se editaron en más de un dispositivo. Se conserva la versión que se muestra ahora.`,
    threadConflicts: (count: number) =>
      count === 1
        ? "1 conversación se resolvió y se reabrió en más de un dispositivo. Abre su página para elegir qué conservar."
        : `${count} conversaciones se resolvieron y se reabrieron en más de un dispositivo. Abre sus páginas para elegir qué conservar.`,
    commentConflicts: (count: number) =>
      count === 1
        ? "1 comentario se editó en más de un dispositivo. Abre su página para elegir qué conservar."
        : `${count} comentarios se editaron en más de un dispositivo. Abre sus páginas para elegir qué conservar.`,
    pageUntitled: "Página sin título",
    blockUntitled: "Bloque sin título",
    threadUntitled: "Conversación",
    commentUntitled: "Comentario",
    templateUntitled: "Plantilla sin título",
    databaseUntitled: "Base de datos sin título",
    dataSourceUntitled: "Fuente de datos sin título",
    pageRecoveryNote:
      "Al restaurarla se crea la página de nuevo fuera de la papelera, con sus bloques y comentarios, en su fuente de datos si aún existe y, si no, en el espacio de trabajo.",
    dataSourceRecoveryNote:
      "Al restaurarla se crea la fuente de datos de nuevo en su base de datos, con sus propiedades, páginas, vistas y plantillas, mientras la base de datos exista.",
    blockRecoveryNote: "Al restaurarlo se crea el bloque de nuevo en su página, con los bloques y comentarios que contiene.",
    threadRecoveryNote: "Al restaurarla se crea la conversación de nuevo en su página, con sus comentarios.",
    commentRecoveryNote: "Al restaurarlo se añade el comentario de nuevo a su conversación, mientras la conversación exista.",
    templateRecoveryNote: "Al restaurarla se crea la plantilla de nuevo con su contenido.",
    databaseRecoveryNote: "Una base de datos vuelve al restaurar el bloque que la contiene, así que por sí sola solo se puede descartar.",
    pageRestored: "Página restaurada",
    pageRestoreFailed: "No se pudo restaurar la página",
    blockRestored: "Bloque restaurado",
    blockRestoreFailed: "No se pudo restaurar el bloque",
    threadRestored: "Conversación restaurada",
    threadRestoreFailed: "No se pudo restaurar la conversación",
    commentRestored: "Comentario restaurado",
    commentRestoreFailed: "No se pudo restaurar el comentario",
    dataSourceRestored: "Fuente de datos restaurada",
    dataSourceRestoreFailed: "No se pudo restaurar la fuente de datos",
    templateRestored: "Plantilla restaurada",
    templateRestoreFailed: "No se pudo restaurar la plantilla",
  },
  conflict: {
    titleTitle: "El título de esta página se editó en más de un dispositivo",
    blockTitle: "Este bloque se editó en dos lugares a la vez",
    valueTitle: (property: string) => `${property} se editó en más de un dispositivo`,
    threadTitle: "Esta conversación se resolvió y se reabrió en más de un dispositivo",
    commentTitle: "Este comentario se editó en más de un dispositivo",
    hint: "Elige la versión que quieres conservar.",
    blockHint: "Elige la versión que quieres conservar, o conserva ambas como bloques separados.",
    blockHintAll: "Elige la versión que quieres conservar, o consérvalas todas como bloques separados.",
    keepBothHint: "Tu texto se queda en el editor hasta que elijas, y conservar ambas lo añade como un bloque nuevo después del texto guardado.",
    empty: "Vacío",
    shown: "Se muestra ahora",
    keepVersion: "Conservar esta versión",
    keepVersionBy: (source: string) => `Conservar la versión de ${source}`,
    copyVersion: "Copiar texto",
    copyVersionBy: (source: string) => `Copiar el texto de ${source}`,
    copyFailed: "No se pudo copiar este texto",
    keepBoth: "Conservar ambas",
    keepAll: "Conservar todas las versiones",
    keptVersion: "Versión conservada",
    keptBoth: "Ambas versiones se conservaron como bloques separados",
    keptAll: "Todas las versiones se conservaron como bloques separados",
    keptAdded: (count: number) => `${count} ${count === 1 ? "bloque añadido" : "bloques añadidos"} después`,
    showBlock: "Mostrar el bloque",
    undo: "Deshacer",
    hide: "Ocultar",
    changed: "Este bloque se editó después de la elección, así que no se puede deshacer",
    versionBy: (person: string, device: string, time: string) => `${person}, ${device}, ${time}`,
    you: "Tú",
    unknownPerson: "Persona desconocida",
    thisDevice: "Este dispositivo",
    otherDevice: "Otro dispositivo",
    resolved: "Este conflicto ya se resolvió",
    failed: "No se pudo resolver el conflicto",
    unfit: "Esta versión ya no encaja en el bloque, así que no se puede usar. Conserva la que se muestra ahora.",
    threadOpen: "Abierta",
    threadResolved: "Resuelta",
    unnamedProperty: "Una propiedad",
    editTitle: "Tu edición de este bloque choca con un cambio guardado más reciente",
    editHint: "Tu texto se queda en el editor hasta que elijas qué conservar.",
    chooseFirst: "Elige qué conservar antes de salir de esta página o cerrar la ventana.",
    heldNotice: "Una edición de Notas espera tu elección",
    heldOpen: "Abrir página",
    removedNotice: "Se eliminó una página con tu texto sin guardar",
    removedCopy: "Copiar texto",
    removedCopyFailed: "No se pudo copiar tu texto sin guardar",
    editRemovedTitle: "Este bloque se eliminó en otro dispositivo mientras lo editabas",
    mine: "Tu texto",
    theirs: "Texto guardado",
    useMine: "Usar tu texto",
    useTheirs: "Usar el texto guardado",
    restoreMine: "Restaurar con mi texto",
    discardMine: "Descartar mi texto",
  },
  mismatch: {
    label: (type: string) => `Guardado como ${type}`,
    hint: "El tipo de la propiedad cambió en otro dispositivo. Convertir escribe este valor en el nuevo tipo en lo que encaje; Descartar lo borra.",
    convert: "Convertir",
    discard: "Descartar",
    failed: "No se pudo cambiar el valor",
    lossy: "Al convertir se pierde parte o todo este valor.",
    previewFailed: "No se pudo comprobar qué conserva la conversión. Inténtalo más tarde.",
    discardTitle: "¿Descartar este valor?",
    discardBody: "El valor escrito en otro dispositivo se quita de esta fila.",
  },
} as const satisfies MessageShape<typeof enSyncMessages>;
