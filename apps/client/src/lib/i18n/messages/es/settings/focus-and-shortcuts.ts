import type { focusAndShortcuts as enFocusAndShortcuts } from "../../en/settings/focus-and-shortcuts";
import type { MessageShape } from "../../types";

export const focusAndShortcuts = {
  focus: {
    optionNone: "Ninguno",
    optionDisabled: "Desactivado",
    minutesShort: (count: number) => `${count} min`,
    everyMinute: "Cada minuto",
    everySeconds: (count: number) => `Cada ${count} segundos`,
    oneMinuteBefore: "1 minuto antes",
    secondsBefore: (count: number) => `${count} segundos antes`,
    escPresses: (count: number) =>
      `${count} ${count === 1 ? "pulsación" : "pulsaciones"} de Esc`,
    everyMinutes: (count: number) => `Cada ${count} minutos`,
    times: (count: number) => `${count} ${count === 1 ? "vez" : "veces"}`,
    idleDetectionHeading: "Detección de inactividad",
    idleThreshold: "Umbral de inactividad",
    idleThresholdDescription: "Pausa el enfoque después de esta inactividad",
    idlePauseDefault: "Pausa por inactividad predeterminada",
    idlePauseDefaultDescription:
      "Activa Pausar por inactividad para eventos Pomodoro nuevos",
    backgroundHeading: "Ejecución en segundo plano",
    androidBackgroundUnavailable:
      "Los ajustes de segundo plano de Android no están disponibles temporalmente.",
    androidAutostart: "Inicio automático en segundo plano",
    androidAutostartDescription:
      "Permite iniciar eventos de Enfoque programados con Ganbaru cerrado",
    androidBattery: "Restricciones del ahorro de batería",
    androidBatteryDescription: "Elige Sin restricciones para Ganbaru",
    pausedFocusWarning: "Aviso de enfoque pausado",
    pausedFocusWarningDescription:
      "Recuérdate reanudar sesiones de enfoque pausadas",
    breakScreenHeading: "Pantalla de descanso",
    endBreakEarly: "Terminar descanso antes",
    endBreakEarlyDescription:
      "Pulsaciones de Esc requeridas antes de que termine el temporizador de descanso",
    extendBreak: "Extender descanso",
    extendBreakDescription:
      "Cuántas extensiones extra de 1 minuto se permiten",
    repeatAfterBreakEnds: "Repetir después del descanso",
    repeatAfterBreakEndsDescription:
      "Reproduce otra vez el sonido de descanso completado hasta que vuelvas",
    warningBeforeBreakEnds: "Aviso antes de que termine el descanso",
    warningBeforeBreakEndsDescription:
      "Reproduce el mismo sonido una vez antes de que el descanso termine",
    blockSystemShortcuts: "Bloquear atajos del sistema",
    blockSystemShortcutsDescription:
      "Evita que te saltes un descanso con teclas como Alt+Tab",
    idlePauseConfirmTitle: "¿Desactivar la pausa por inactividad predeterminada?",
    idlePauseConfirmMessage:
      "La pausa por inactividad es una función importante de productividad. Mantiene honesto el tiempo de enfoque cuando te alejas.",
    turnOff: "Desactivar",
    keepOn: "Mantener activado",
    disableBreakEndTitle: "¿Desactivar terminar descansos antes?",
    disableBreakEndMessage:
      "La pantalla de descanso ocultará la opción de terminar con Esc. Tendrás que esperar a que termine el temporizador de descanso.",
    disable: "Desactivar",
    keepCurrent: "Mantener actual",
    disableBreakExtensionTitle: "¿Desactivar extensiones de descanso?",
    disableBreakExtensionMessage:
      "La pantalla de descanso ocultará el atajo de extensión. No podrás agregar tiempo extra de descanso.",
    experimentalHeading: "Experimental",
    adaptivePreset: "Opción de Pomodoro adaptativo",
    adaptivePresetDescription: "Preajuste que ajusta la duración del enfoque y los descansos según cómo van tus sesiones",
    adaptivePresetConfirmTitle: "¿Activar Pomodoro adaptativo?",
    adaptivePresetConfirmMessage: "Todavía está en desarrollo y aún no se recomienda usarlo.",
    turnOn: "Activar",
    keepOff: "Mantener desactivado",
  },
  shortcuts: {
    shortcutsLabel: "Atajos:",
  },
} as const satisfies MessageShape<typeof enFocusAndShortcuts>;
