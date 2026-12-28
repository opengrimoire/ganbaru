import type {
  focusDialog as enFocusDialog,
  pomodoroNotification as enPomodoroNotification,
  pomodoroOverlay as enPomodoroOverlay,
} from "../en/focus";
import type { MessageShape } from "../types";

export const focusDialog = {
  stopMessage: "Todas las funciones de enfoque se detendrán",
  stopSession: "Detener sesión",
  resumeTitle: "¿Reanudar sesión de enfoque?",
  awayMessage: (duration: string) => `Estuviste ausente durante ${duration}`,
  resume: "Reanudar",
  stopSessionCancel: "Detener sesión",
  awayHoursMinutes: (hours: number, minutes: number) => `${hours} h ${minutes} min`,
  awayHours: (hours: number) => `${hours} h`,
  awayMinutes: (minutes: number) => `${minutes} min`,
  awaySeconds: (seconds: number) => `${seconds} s`,
} as const satisfies MessageShape<typeof enFocusDialog>;

export const pomodoroOverlay = {
  focusPausedTitle: "Sesión de enfoque pausada",
  focusFailedTitle: "La sesión de enfoque falló",
  breakCompleteTitle: "Listo para volver",
  eventFinishedTitle: "Evento terminado",
  dayCompletedTitle: "Día completado",
  workweekCompletedTitle: "Semana laboral completada",
  pressAnyKey: "pulsa cualquier tecla para continuar",
  tapToContinue: "toca para continuar",
  extendBreakMinute: "Extender el descanso 1 minuto",
  endBreak: "Terminar el descanso",
  endBreakTaps: (count: number, required: number) => `${count} de ${required}`,
  returnToFocus: "Volver al enfoque",
  breakOvertime: (time: string) => `El descanso terminó hace ${time}`,
  breakActionFailed: "No se pudo actualizar el descanso, inténtalo de nuevo.",
  resumeFocus: "reanudar enfoque",
  restartFocus: "reiniciar enfoque",
  extendBreak: "extender el descanso",
  endBreakNow: "terminar tu descanso ahora",
  press: "Pulsa",
  to: "para",
  extendBreakHint: (shortcut: string) => `Pulsa ${shortcut} para extender el descanso`,
  endBreakHint: (shortcut: string) => `Pulsa ${shortcut} para terminar tu descanso ahora`,
} as const satisfies MessageShape<typeof enPomodoroOverlay>;

export const pomodoroNotification = {
  endingWarningTitle: "Tu sesión de enfoque está por terminar",
  extendFocusLabel: "Extender el enfoque 3 minutos",
  pausedReminderTitle: "La sesión de enfoque está pausada",
  pausedReminderBody: "Tu sesión de enfoque sigue pausada.",
  resumeFocusLabel: "Reanudar el enfoque",
  dismissPromptsLabel: "Dejar de preguntar",
  activityOtherDevice: "Otro dispositivo",
  activityFocusing: (device: string, event: string | null) =>
    event ? `${device} está en una sesión de enfoque: ${event}` : `${device} está en una sesión de enfoque`,
  activityOnBreak: (device: string, event: string | null) =>
    event ? `${device} está en un descanso de ${event}` : `${device} está en un descanso`,
  activityPaused: (device: string, event: string | null) =>
    event ? `${device} pausó ${event}` : `${device} pausó el enfoque`,
  activityWaiting: (device: string) => `Esperando a ${device}`,
  activityNotSent: (device: string) => `No se pudo enviar la solicitud a ${device}`,
  activityNoAnswer: (device: string) => `${device} no respondió`,
  activityStateChanged: (device: string) => `La sesión en ${device} ya había cambiado`,
  activityNotAllowed: (device: string) => `${device} no puede hacer eso en este momento`,
  commitmentDueTitle: "Sesión de enfoque pendiente",
  commitmentDueText: "Abre Ganbaru para comenzar tu sesión programada.",
  channelName: "Sesiones de enfoque",
  channelDescription: "Progreso persistente de las sesiones de enfoque activas",
  alertsChannelName: "Alertas de enfoque",
  alertsChannelDescription: "Alertas cuando terminan las fases de enfoque y descanso",
  focusTitle: "Enfoque",
  shortBreakTitle: "Descanso corto",
  longBreakTitle: "Descanso largo",
  pausedText: "En pausa",
  focusCompleteTitle: "Enfoque completado",
  breakCompleteTitle: "Listo para volver",
  sessionCompleteText: "Abre Ganbaru para continuar.",
} as const satisfies MessageShape<typeof enPomodoroNotification>;
