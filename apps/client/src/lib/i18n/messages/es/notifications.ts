import type { notifications as enNotifications } from "../en/notifications";
import type { MessageShape } from "../types";

export const notifications = {
  title: "Notificaciones",
  open: (count: number) => (count === 0 ? "Notificaciones" : `Notificaciones, ${count} sin leer`),
  readAll: "Leer todo",
  empty: "Sin notificaciones",
  loadFailed: "Algunas notificaciones no se pudieron cargar",
  unread: "Sin leer",
  invitation: (name: string) => `${name} te invitó`,
  invitationUnknown: "Nueva invitación",
  approval: (name: string) => `${name} quiere unirse`,
  approvalUnknown: "Alguien quiere unirse",
  transfer: (name: string) => `${name} te ofrece la propiedad`,
  transferUnknown: "Oferta de propiedad",
  contactRequest: (name: string) => `${name} quiere ser tu contacto`,
  noteMention: (name: string) => `${name} te mencionó en Notas`,
  noteMentionUnknown: "Te mencionaron en Notas",
  syncConflicts: "Tus dispositivos hicieron cambios distintos",
  lateChanges: (count: number) => (count === 1 ? "1 cambio tardío por revisar" : `${count} cambios tardíos por revisar`),
  contest: "Dos dispositivos quieren ser el ancla",
  recoveryKit: "Guarda tu kit de recuperación",
  backupFailed: "Las copias automáticas no están funcionando",
  backupReason: {
    noRecoveryKit: "Esta bóveda no tiene kit de recuperación",
    folderUnavailable: "La carpeta de copias no está disponible",
    failed: "No se pudo escribir la última copia",
  },
  appUpdate: "Actualización de Ganbaru disponible",
} as const satisfies MessageShape<typeof enNotifications>;
