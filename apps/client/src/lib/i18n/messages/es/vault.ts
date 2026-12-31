import type {
  dataFolderError as enDataFolderError,
  language as enLanguage,
  syncDevices as enSyncDevices,
  vaultSetup as enVaultSetup,
} from "../en/vault";
import type { MessageShape } from "../types";

export const vaultSetup = {
  welcomeHeadline: "Pomodoro guiado por tu calendario",
  film: {
    description:
      "Una breve animación de un día en la app: se dibuja en el calendario una sesión larga justo antes de otra ya planeada con el Pomodoro Creativo, y el panel del evento se abre sobre ella. Al elegir el proyecto Tesis del grupo Universidad, la sesión toma el color del proyecto y su Pomodoro Extendido, así que solo se escribe el título antes de guardar. Las dos sesiones comparten un riel de enfoque que lleva un solo ritmo por ambas, así que los descansos de la segunda sesión se mueven cuando la primera se une a ella y toma el ritmo de su proyecto. La primera sesión pasa por un descanso hasta su final, la segunda continúa hasta completar el día, y luego ambas aparecen junto a los demás eventos de la semana, donde unos íconos marcan las comidas que se repiten, las sesiones con música y las reuniones.",
    writeChapter: "Escribir capítulo 3",
    reviewNotes: "Revisar notas",
    lunch: "Comida",
    draftOutline: "Escribir esquema",
    readSources: "Leer fuentes",
    teamMeeting: "Reunión de equipo",
    problemSet: "Hoja de ejercicios",
    gym: "Gimnasio",
    universityGroup: "Universidad",
    healthGroup: "Salud",
    personalGroup: "Personal",
    thesisProject: "Tesis",
    assignmentsProject: "Tareas",
  },
  language: {
    headline: "Elige tu idioma",
    body: "Puedes cambiarlo después en Ajustes > Apariencia.",
  },
  blocker: {
    mailTab: "Recibidos",
    newTab: "Nueva pestaña",
    yTab: (name: string) => `Inicio / ${name}`,
    blockedAs: (host: string, category: string) => `${host} está bloqueado como ${category}`,
    encouragement: "Mantente fuerte y sigue adelante.",
    focusLeft: (time: string) => `${time} restantes de enfoque`,
    breakLeft: (time: string) => `${time} restantes de descanso`,
    limitReached: (host: string, limit: string) => `${host} alcanzó el límite de ${limit} de hoy`,
    limitReturn: (time: string) => `El límite es de ${time} al día, vuelve mañana.`,
  },
  blocking: {
    headline: "Sin distracciones mientras trabajas",
    sceneDescription:
      "Una breve animación de un evento del Calendario con Pomodoro, sobre el navegador de una laptop y un teléfono. Bluedit está abierto en el navegador hasta que empieza el evento; entonces la página de bloqueo de Ganbaru lo reemplaza, y Y escrito en la barra de direcciones recibe la misma página. Egogram abierto en el teléfono vuelve a la pantalla de inicio con una notificación, y lo mismo pasa en cada intento. Cuando termina el evento, Y abre en el navegador y Egogram abre como siempre.",
  },
  limits: {
    headline: "Límites compartidos en cada dispositivo",
    sceneDescription:
      "Una breve animación de un límite para redes sociales de una hora al día y siete horas a la semana, con una barra para cada uno. El tiempo en Y en el navegador de una laptop llena parte de las dos barras; luego se cierra la pestaña de Y y Egogram en un teléfono llena el resto del día, y cada uno aparece bajo las barras con su color cuando se usa. Al agotarse la hora, Egogram vuelve a la pantalla de inicio con una notificación, y cada vez que se abre de nuevo vuelve ahí al instante. De vuelta en la laptop, Y escrito en una pestaña nueva abre la página de bloqueo de Ganbaru, y lo mismo pasa con Bluedit.",
  },
  music: {
    headline: "Tus playlists empiezan automáticamente",
    sceneDescription:
      "Una breve animación del creador de playlists: una canción local se agrega a la playlist Trabajo (concentración) y luego un video de YouTube a Descanso (tranquilo). En el Calendario, un evento toma el proyecto Tesis, que no tiene música propia, y en su sección de Música se elige Trabajo (concentración) para la concentración y Descanso (tranquilo) para los descansos cortos. Cuando el Pomodoro del evento empieza solo, una notificación muestra que suena automáticamente una canción local de Trabajo (concentración), y cuando empieza el descanso, otra muestra el video de YouTube de Descanso (tranquilo).",
    phoneSceneDescription:
      "Una breve animación del creador de playlists: una canción local se agrega a la playlist Trabajo (concentración) y luego otra a Descanso (tranquilo). En el Calendario, un evento toma el proyecto Tesis, que no tiene música propia, y en su sección de Música se elige Trabajo (concentración) para la concentración y Descanso (tranquilo) para los descansos cortos. Cuando el Pomodoro del evento empieza solo, una notificación muestra que suena automáticamente una canción de Trabajo (concentración), y cuando empieza el descanso, otra muestra la canción de Descanso (tranquilo).",
    playingNotice: (track: string, playlist: string) => `Reproduciendo ${track} de ${playlist}`,
  },
  projects: {
    headline: "Predeterminados para cada proyecto",
    sceneDescription:
      "Una breve animación de las opciones del Calendario, que muestran todos los proyectos, y de los predeterminados de eventos del proyecto Novela, abiertos desde ahí, donde el nombre del evento se fija en Sesión de escritura, la duración en 2 horas y el Pomodoro en Creativo, se desactiva la música del grupo, se elige una playlist para el enfoque, los descansos cortos y los descansos largos, y los predeterminados se guardan y se cierran. Luego se arrastra un evento nuevo, y al elegir Novela para él recibe el color del proyecto, el nombre Sesión de escritura, 2 horas, el Pomodoro Creativo y las tres playlists.",
    project: "Novela",
    eventName: "Sesión de escritura",
    task: {
      outlinePlot: "Esbozar la trama",
      writeOpening: "Escribir la escena inicial",
      buildCharacters: "Crear los perfiles de personajes",
      researchSetting: "Investigar la ambientación",
      draftChapter: "Escribir el capítulo 2",
      outlineScenes: "Esbozar las escenas",
      firstDraft: "Escribir el primer borrador",
    },
    status: {
      backlog: "Pendiente",
      todo: "Por hacer",
      inProgress: "En progreso",
      inReview: "En revisión",
      blocked: "Bloqueado",
      done: "Hecho",
    },
  },
  profile: {
    headline: "Crea tu perfil",
  },
  ownProjects: {
    headline: "¿En qué trabajas?",
    ungrouped: "Proyectos sin grupo",
    projectPlaceholders: {
      thesis: "Proyecto (p. ej. Tesis)",
      startup: "Proyecto (p. ej. Startup)",
      novel: "Proyecto (p. ej. Novela)",
      physics: "Proyecto (p. ej. Física II)",
      website: "Proyecto (p. ej. Sitio web)",
      japanese: "Proyecto (p. ej. Aprender japonés)",
    },
    groupPlaceholders: {
      university: "Grupo (p. ej. Universidad)",
      company: "Grupo (p. ej. Empresa)",
      personal: "Grupo (p. ej. Personal)",
    },
    createGroup: "Crear un grupo de proyectos",
    save: "Guardar proyectos",
    removeProject: (project: string) => project ? `Quitar ${project}` : "Quitar el proyecto",
    removeGroup: (group: string) => group ? `Quitar el grupo ${group}` : "Quitar el grupo",
    saveFailed: "No se pudieron guardar algunos proyectos, inténtalo de nuevo.",
  },
  tasks: {
    headline: "Gestiona tus proyectos y tareas",
    sceneDescription:
      "Una breve animación de la vista de lista del proyecto Novela. La tarea Escribir el capítulo 2 se escribe al final de la lista y se agrega, luego se expande para agregarle las subtareas Esbozar las escenas y Escribir el primer borrador. Después, su estado y el de su primera subtarea se cambian a En progreso y su prioridad a Alta desde sus celdas en la tabla.",
  },
  notes: {
    headline: "Notas para cada proyecto",
    sceneDescription:
      "Una breve animación de la página Personajes en las notas del proyecto Novela, que empieza con una línea de texto, el encabezado Hilos abiertos y una viñeta. Escribir tres almohadillas y un espacio en la línea siguiente la convierte en el encabezado El secreto de Llain, y debajo se escribe un párrafo. Luego una barra en la línea siguiente abre el menú de barra, una búsqueda corta lo reduce a Aviso, y se elige Aviso para agregar el aviso Decidir qué vio Llain en la estación. Más abajo, una fila llamada Finnar V. Llain se agrega a la base de datos Reparto de la página y recibe el rol Aliado, luego la base de datos cambia a su vista de tablero, que muestra una columna por cada rol y se desplaza de lado hasta la columna Aliado. De vuelta arriba en la página, un clic derecho en la primera línea abre su menú, donde Cita, dentro de Párrafo, convierte la línea en una cita. Luego el puntero se detiene en Personajes, en la barra superior, para listar las notas y carpetas del proyecto, y en la carpeta Ambientación para mostrar la carpeta y las notas que contiene. Después, un clic en la franja lateral abre la barra lateral, donde la misma carpeta se despliega.",
    sceneDescriptionTouch:
      "Una breve animación de la página Personajes en las notas del proyecto Novela, que empieza con una línea de texto, el encabezado Hilos abiertos y una viñeta. Escribir tres almohadillas y un espacio en la línea siguiente la convierte en el encabezado El secreto de Llain, y debajo se escribe un párrafo. Luego una barra en la línea siguiente abre el menú de barra, una búsqueda corta lo reduce a Aviso, y se elige Aviso para agregar el aviso Decidir qué vio Llain en la estación. Más abajo, una fila llamada Finnar V. Llain se agrega a la base de datos Reparto de la página y recibe el rol Aliado, luego la base de datos cambia a su vista de tablero, que muestra una columna por cada rol y se desplaza de lado hasta la columna Aliado. De vuelta arriba en la página, mantener presionada una palabra de la primera línea la selecciona y abre su menú, donde Cita, dentro de Párrafo, convierte la línea en una cita. Luego, deslizar la página hacia la derecha descubre la barra lateral con las notas y carpetas del proyecto, donde tocar la carpeta Ambientación muestra lo que contiene, y deslizar de vuelta regresa a la página.",
    page: "Personajes",
    quote: "En este libro, todos esconden algo.",
    quoteWord: "esconden",
    threads: "Hilos abiertos",
    bullet: "La carta de Unnde desaparece",
    heading: "El secreto de Llain",
    paragraph: "Unnde y el Dr. Moore crecieron en la misma calle, y solo Llain sabe por qué dejaron de hablarse.",
    slashQuery: "avi",
    callout: "Decidir qué vio Llain en la estación.",
    database: "Reparto",
    name: "Nombre",
    role: "Rol",
    roles: { lead: "Principal", villain: "Villano", ally: "Aliado" },
    characters: {
      unnde: "Miss Unnde Rstanding",
      hiro: "Hiro",
      adrahma: "Adrahma Queen",
      anne: "Anne T. Aggonist",
      moore: "Dr. Platar Moore",
      llain: "Finnar V. Llain",
    },
    navigation: {
      chapters: "Capítulos",
      research: "Investigación",
      worldbuilding: "Ambientación",
      plot: "Esquema de la trama",
      style: "Guía de estilo",
      timeline: "Cronología",
      maps: "Mapas",
      glossary: "Glosario",
      oldTown: "Casco antiguo",
      station: "La estación",
    },
  },
  quickNotes: {
    headline: "Anótalo antes de que se te escape",
    sceneDescription:
      "Una breve animación de las notas rápidas, abiertas desde el Calendario, donde una lista de compras se fija sobre notas con las etiquetas Citas, Diario y Referencias, con fotos de flores para dibujar, una idea nueva se escribe, recibe la etiqueta Ideas y un boceto rápido de la interfaz, y el filtro Diario deja solo las entradas del diario, donde una entrada nueva con el color y el fondo de Diario se titula con la fecha de hoy y recibe una breve grabación de voz antes de que el panel se cierre.",
    notes: {
      kidlin: "«Si puedes escribir un problema con claridad, ya has resuelto la mitad».\n- Ley de Kidlin.",
      flowers: "Flores que quiero dibujar",
      groceries: "Compras de la semana",
      journalYesterday: "Terminé el informe antes de comer y me tomé la tarde libre. Hacía semanas que no me sentía tan bien.",
      dentist: "Llamar al dentista antes del viernes",
      dashboard: "Diseño del panel: una barra lateral, tres datos arriba y una gráfica abajo",
      journalEarlier: "Dormí mal, pero correr por la mañana ayudó. Pasos pequeños.",
    },
    checklist: { eggs: "Huevos", bread: "Pan", tomatoes: "6 tomates" },
    referencesTag: "Referencias",
  },
  chat: {
    headline: "Suma la IA solo cuando la quieras",
    sceneDescription:
      "Una breve animación del chat en el proyecto Novela. La barra lateral se abre para mostrar los canales del proyecto y se vuelve a plegar. Luego se menciona a Opus en una pregunta sobre lo que Llain sabe de Unnde, y responde en el hilo del mensaje tras leer el capítulo 2 y buscar a Llain. Después, un clic derecho en la pestaña del canal la pone en un grupo de pestañas nuevo llamado Escritura, y la pestaña Personajes se une al grupo desde su propio menú.",
    sceneDescriptionTouch:
      "Una breve animación del chat en el proyecto Novela. Al deslizar la página a la derecha aparece la barra lateral con los canales del proyecto, y al tocar el canal general se vuelve a él. Luego se menciona a Opus en una pregunta sobre lo que Llain sabe de Unnde, y responde en el hilo del mensaje tras leer el capítulo 2 y buscar a Llain. Después, el hilo se cierra arrastrándolo hacia abajo, al deslizar la página a la izquierda aparecen las pestañas, y la pestaña Personajes se mantiene presionada y se suelta sobre la del canal para formar un grupo de pestañas llamado Escritura.",
    channel: "general",
    channels: { research: "investigación", coverArt: "portada" },
    tabGroup: "Escritura",
    prompt: "lee el capítulo 2 y dime qué sabe Llain de Unnde.",
    searchQuery: "Llain",
    chapterPath: "capitulos/02.md",
    reply:
      "En el capítulo 2, Llain ve a Unnde salir de la estación con la carta, pero nunca se lo cuenta al Dr. Moore. Ese silencio podría preparar su discusión en el capítulo 3.",
  },
  websites: {
    headline: "¿Qué sitios web te distraen?",
  },
  apps: {
    headline: "¿Qué apps te distraen?",
    blockedApps: "Apps bloqueadas",
    blockedAppsDescription: "Se bloquean además de las categorías",
    exceptionsDescription: "Siempre disponibles",
  },
  ownLimits: {
    headline: "Límites de tiempo compartidos entre sitios web, apps y dispositivos",
    time: (hours: number, minutes: number) =>
      [hours > 0 ? `${hours} h` : "", minutes > 0 ? `${minutes} min` : ""].filter(Boolean).join(" "),
    timePerDay: (time: string) => `${time} al día`,
    timePerWeek: (time: string) => `${time} a la semana`,
    timeFor: (name: string) => `Tiempo diario de ${name}`,
    weeklyTimeFor: (name: string) => `Tiempo semanal de ${name}`,
    limitFor: (name: string) => `Límite de ${name}`,
    dailyTime: "Tiempo diario",
    weeklyTime: "Tiempo semanal",
    hours: "Horas",
    minutes: "Minutos",
    more: (unit: string) => `Más ${unit.toLowerCase()}`,
    less: (unit: string) => `Menos ${unit.toLowerCase()}`,
    newLimit: "Nuevo límite",
  },
  extension: {
    headline: "Instala la extensión para bloquear sitios web",
    installed: "La extensión está instalada y conectada.",
    notDetected: "La extensión aún no se ha detectado.",
    disconnected: "La extensión ya se había conectado, así que abre tu navegador para reconectarla.",
    checkAgain: "Revisar de nuevo",
    sceneDescription:
      "Una animación corta de un navegador, donde se pega la dirección de la página de extensiones en una pestaña nueva desde el menú de la barra de direcciones, se activa el modo de desarrollador, se arrastra la carpeta extension a la página, se cierra el administrador de archivos y se activa Ganbaru en la lista de extensiones.",
    scene: {
      title: "Extensiones",
      newTab: "Nueva pestaña",
      developerMode: "Modo de desarrollador",
      dropToInstall: "Suelta para instalar",
      undo: "Deshacer",
      cut: "Cortar",
      copy: "Copiar",
      paste: "Pegar",
      pasteAndGo: (address: string) => `Pegar e ir a ${address}`,
      delete: "Eliminar",
      selectAll: "Seleccionar todo",
      manageSearch: "Administrar motores de búsqueda",
      showFullUrls: "Mostrar siempre URLs completas",
    },
  },
  musicTabs: {
    headline: "Reproduce YouTube y Spotify en tu navegador",
    installFirst: "Después de instalar la extensión, activa la música de YouTube o de Spotify en ella.",
    turnOn: "Activa la música de YouTube o de Spotify en la extensión de Ganbaru.",
    on: "La música de YouTube y de Spotify está activada.",
    onlyOn: {
      youtube: "La música de YouTube está activada, y también puedes activar la de Spotify en la extensión de Ganbaru.",
      spotify: "La música de Spotify está activada, y también puedes activar la de YouTube en la extensión de Ganbaru.",
    },
  },
  agents: {
    headline: "Usa los agentes de IA que ya tienes",
    listLabel: "Agentes de IA en esta computadora",
    checkFailed: "Ganbaru no pudo revisar los agentes de IA de esta computadora.",
    setupFailed: "Ganbaru no pudo abrir el formulario de configuración.",
  },
  about: {
    headline: "Gratis y de código abierto",
    body: "Tus datos se quedan en tus dispositivos y se sincronizan directamente entre ellos, sin inicio de sesión, anuncios ni telemetría. App y código son tuyos para siempre.",
    sceneDescription:
      "Una breve animación del repositorio público del código fuente de Ganbaru en un navegador, con sus archivos y su licencia AGPL 3.0 a la vista. Un clic en Star le da una estrella al repositorio.",
  },
  stepProgress: (current: number, total: number) => `Paso ${current} de ${total}`,
  licenseButton: "Licencia (AGPL 3.0)",
  sourceCode: "Código fuente",
  sourceOpenError: "No se pudo abrir el código fuente. Visita github.com/opengrimoire/ganbaru en tu navegador.",
  continue: "Continuar",
  openFailed: "Ganbaru no pudo abrir tu bóveda; reintenta o reinicia la aplicación si continúa.",
  busy: "Tu bóveda está ocupada terminando otro trabajo, así que reintenta en un momento.",
  openFailedPairing:
    "Ganbaru no pudo abrir tu bóveda porque los datos de dispositivos de sincronización guardados en esta computadora están dañados o son de otra versión.",
  title: "Elige dónde guardar tus datos",
  defaultLocation: "Carpeta predeterminada",
  useDefaultFolder: "Continuar con la carpeta predeterminada",
  changeFolder: "Elegir otra carpeta",
  importFolder: "Importar una carpeta existente",
  data: {
    illustrationDescription:
      "Una ilustración de la carpeta de Ganbaru en un explorador de archivos, con carpetas para imágenes y archivos de proyectos, la base de datos que guarda tu calendario, tareas y notas, y el archivo que nombra la carpeta.",
    home: "Inicio",
  },
} as const satisfies MessageShape<typeof enVaultSetup>;

export const dataFolderError = {
  startup:
    "No se puede abrir esta carpeta. Elige otra o importa una existente.",
  default:
    "No se puede usar la carpeta predeterminada. Revisa sus permisos o elige otra.",
  change:
    "No se puede usar esta carpeta. Elige una carpeta vacía o una de Ganbaru.",
  import:
    "No se puede importar esta carpeta. Elige la de tu instalación anterior.",
  backup: "No se pudo crear la copia de seguridad.",
  restore: "No se pudo restaurar esta copia de seguridad.",
  general: "No se puede usar esta carpeta.",
  unknown: "Error de carpeta desconocido.",
  permission:
    "No se puede acceder a esta carpeta. Revisa los permisos o elige otra.",
  database:
    "No se pueden abrir los datos de esta carpeta. Restaura una copia o elige otra.",
  defaultNotValid:
    "La carpeta predeterminada contiene otros archivos. Muévelos o elige otra carpeta.",
  folderNotEmpty:
    "Esta carpeta no está vacía. Elige una carpeta vacía o una de Ganbaru.",
  missingMarker:
    "No se reconoce esta carpeta. Elige la carpeta principal de Ganbaru.",
  damagedMarker:
    "La información de esta carpeta está dañada. Restaura una copia o elige otra.",
  newerSchema:
    "Esta carpeta necesita una versión más nueva. Actualiza Ganbaru.",
  notGanbaruFolder:
    "No es una carpeta de Ganbaru. Elige la de tu instalación anterior.",
  notFound:
    "No se encontró la carpeta. Elige otra o importa una existente.",
  openElsewhere:
    "Esta carpeta está abierta en otra app de Ganbaru. Cierra esa app o elige otra carpeta.",
  enrolledAndroidNewVault:
    "Este teléfono se sincroniza con otros dispositivos. Quítalo primero de la sincronización y luego empieza una bóveda nueva.",
  enrolledAndroid:
    "Este teléfono se sincroniza con otros dispositivos. Quítalo primero de la sincronización y luego restaura.",
  anchorRollback:
    "Este es el dispositivo principal, y esta copia desharía cambios que tus otros dispositivos ya siguen. Haz principal a otro dispositivo o quita esos dispositivos y luego restaura.",
  lostDatabase:
    "Faltan los datos de esta carpeta, así que no se abrió para no empezar de cero. Elige otra carpeta o importa una copia.",
  lostDatabaseMobile:
    "Faltan los datos de Ganbaru en este teléfono, así que no se abrieron para no empezar de cero; restaura un archivo de copia o una copia anterior de abajo, o empieza una bóveda nueva.",
} as const satisfies MessageShape<typeof enDataFolderError>;

export const language = {
  preferenceLabel: "Idioma de la interfaz",
  preferenceDescription: "Idioma de los menús, botones y mensajes",
  systemOption: "Idioma del sistema",
} as const satisfies MessageShape<typeof enLanguage>;

export const syncDevices = {
  heading: "Dispositivos",
  androidOnboardingTitle: "Conecta este teléfono",
  networkAccessDescription:
    "Permite que Ganbaru reciba conexiones de tu teléfono en esta red.",
  allowNetworkAccess: "Permitir conexión del teléfono",
  networkAccessConfirmTitle: "¿Permitir la conexión del teléfono?",
  networkAccessConfirmMessage:
    "El firewall de Linux protege tu computadora de conexiones no deseadas. Ganbaru necesita su permiso para sincronizar tu teléfono con esta computadora mediante tu red local. Linux te pedirá tu contraseña, que Ganbaru nunca ve ni guarda.",
  networkAccessNetworkConfirmMessage:
    "Permitiste las conexiones del teléfono en otra red que usa las mismas direcciones que esta. ¿Permitirlas también en esta red? Linux no te pedirá tu contraseña.",
  networkAccessNetworkConfirmation: "Tus dispositivos no pueden conectarse hasta que permitas esta red",
  networkAccessRevokeTitle: "¿Quitar el acceso a la red local?",
  networkAccessRevokeMessage:
    "El firewall de Linux permite actualmente que tus dispositivos se conecten con Ganbaru en esta red local. Linux te pedirá tu contraseña para quitar ese permiso. Ganbaru nunca ve ni guarda tu contraseña.",
  networkAccessRevokeAction: "Quitar acceso",
  networkAccessHeading: "Acceso a la red local",
  networkAccessAllowed: "Permite que tus dispositivos se conecten a esta computadora",
  networkAccessNotRequired: "No se requiere permiso del firewall",
  networkAccessGranted: "Las conexiones del teléfono están permitidas en esta red.",
  networkAccessRevoked: "Se quitó el acceso para conectar el teléfono.",
  networkAccessManual:
    "Ganbaru no puede solicitar acceso a la red automáticamente en este sistema Linux",
  noDevices: "No hay otros dispositivos",
  anchorServer: "Servidor con copia completa",
  relayServer: "Servidor cifrado",
  syncSettings: "Ajustes de sincronización",
  desktopDevice: "Computadora",
  androidDevice: "Teléfono",
  syncedDevices: "Dispositivos sincronizados",
  syncedDevicesDescription: "Dispositivos que mantienen al día una copia de esta bóveda",
  addDevice: "Añadir dispositivo",
  computerCode: {
    show: "Muestra un código",
    enter: "escribe uno",
  },
  joinServer: "¿Ya tienes tu bóveda en un servidor? Escribe su código de configuración",
  connectTitle: "Conectar con",
  connectTitleYour: "Conectar con tu",
  computerSteps: {
    open: "En tu otra computadora, abre",
    copy: "Elige otra computadora y copia su código",
    install: "Instala Ganbaru en tu computadora",
    installOther: "Instala Ganbaru en la otra computadora",
    goTo: "Ve a",
    goToThere: "Ahí, ve a",
    enterThisCode: "Elige otra computadora y escribe este código",
  },
  phoneSteps: {
    install: "Instala Ganbaru en tu teléfono",
  },
  codePlaceholder: "Código",
  codeInvalid: "Ese código no es válido. Copia uno nuevo de la otra computadora e inténtalo de nuevo.",
  codeExpired: "Ese código venció. Obtén uno nuevo de la otra computadora e inténtalo de nuevo.",
  connectAction: "Conectar",
  connectingAction: "Conectando…",
  copyCode: "Copiar código",
  codeCopied: "Código copiado",
  copyCodeFailed: "No se pudo copiar el código.",
  enrollmentCode: "Código de confirmación",
  enrollmentApprove: "Aprobar",
  enrollmentDecline: "Rechazar",
  enrollmentWaitingTitle: "Confirma en tu otro dispositivo",
  enrollmentDeclined: "La otra computadora rechazó este dispositivo. Obtén ahí un código nuevo e inténtalo de nuevo.",
  enrollmentUnanswered:
    "La otra computadora no aprobó este dispositivo a tiempo. Mantén abierto su código e inténtalo de nuevo.",
  enrollmentBusy: "Otro dispositivo espera aprobación en la otra computadora. Espera a que se responda e inténtalo de nuevo.",
  enrollmentReplaced: "La otra computadora creó un código nuevo. Usa el código nuevo para intentarlo de nuevo.",
  enrollmentGone: "Ese dispositivo dejó de esperar aprobación.",
  qrAlt: "Código QR para añadir un dispositivo",
  refreshesIn: (time: string) => `El código se renueva en ${time}`,
  refreshingCode: "Renovando código...",
  scanQr: "Escanear código QR de la computadora",
  cameraAllow: "Usar cámara",
  cameraStarting: "Iniciando cámara",
  cameraFailed: "No se pudo iniciar la cámara.",
  codeMode: {
    scan: "Escanea",
    paste: "pega",
    pairingCode: "el código",
    serverCode: "el código que muestra",
  },
  skipForNow: "Omitir por ahora",
  skipNotice: "Tus datos no tendrán una copia en ningún otro lugar hasta que configures la sincronización o un respaldo en Ajustes > Datos.",
  skipNoticeAcknowledge: "Entendido",
  continue: "Continuar",
  connectTabs: {
    phone: "tu teléfono",
    phoneComputer: "computadora",
    phoneServer: "servidor",
    phoneServerLead: "un",
    computer: "otra computadora",
    server: "un servidor",
  },
  serverConnect: {
    outcome: "Esta computadora se une a la bóveda del servidor en una carpeta nueva.",
    startOutcome: "Si el servidor es nuevo, recibe una copia de esta bóveda. Si ya tiene una, esta computadora se une a esa bóveda en una carpeta nueva.",
    scan: "Escanear el código QR del servidor",
    codeLabel: "Código de configuración del servidor",
    useKit: "Usar el kit de recuperación",
    kitPrompt: "¿El servidor rechazó este dispositivo?",
    kitLabel: "Código del kit de recuperación",
    kitDialogTitle: "Usar el kit de recuperación",
    kitDialogMessage: "Escribe el código del kit de recuperación que guardaste. Permite que este teléfono se una aunque el servidor lo haya rechazado.",
    kitAdded: "Kit de recuperación agregado.",
    removeKit: "Quitar",
    errors: {
      code: "El servidor rechazó este código de configuración. Imprime uno nuevo en el servidor e inténtalo de nuevo.",
      kit: "Este código del kit de recuperación está mal escrito. Revisa cada grupo.",
      rejected: "El servidor rechazó este kit de recuperación. Puede pertenecer a otra bóveda.",
      joinRejected: "El servidor se negó a agregar este dispositivo. Inténtalo de nuevo con tu kit de recuperación.",
      waiting: "El servidor agrega este dispositivo cuando el dispositivo principal de la bóveda esté en línea. Abre Ganbaru en tus otros dispositivos e inténtalo de nuevo con el mismo código.",
      notEnrolled: "La bóveda de este servidor aún no agregó este dispositivo. Inténtalo de nuevo en un momento.",
      noVault: "Este servidor aún no ejecuta ninguna bóveda. Agrégalo primero desde una computadora que tenga la bóveda.",
      alreadyOpen: "Esta bóveda ya está abierta en este dispositivo.",
      wrongKit: "Este kit de recuperación no pertenece a la bóveda de este servidor. Revisa el kit y el código de configuración.",
      unreachable: "Este dispositivo no pudo llegar al servidor. Comprueba que esté en marcha y, si tiene un cortafuegos, permite su puerto (43823 por defecto) desde esta red.",
      failed: "Este dispositivo no pudo conectarse al servidor. Comprueba que el servidor esté en marcha e inténtalo de nuevo con un código de configuración nuevo.",
    },
  },
  copyHere: "Copiar la bóveda a este dispositivo",
  copyHereDescription: "Copia aquí la bóveda sincronizada para empezar a sincronizar este dispositivo.",
  copied: "La bóveda sincronizada ya está en este dispositivo.",
  copyInProgress: "La bóveda sincronizada ya se está copiando a este dispositivo.",
  firstCopyTitle: "¿Copiar la bóveda sincronizada a este dispositivo?",
  firstCopyAndroid:
    "La bóveda sincronizada reemplaza la bóveda de este teléfono, cuyos datos no se pueden combinar con ella. Ganbaru guarda una copia de la bóveda reemplazada en este teléfono, que puedes exportar o eliminar en Ajustes > Datos.",
  firstCopyDesktop:
    "Ganbaru copia la bóveda sincronizada en su propia carpeta de esta computadora. Tu bóveda actual no cambia y sigue en la lista de bóvedas.",
  firstCopyConfirm: "Copiar bóveda",
  joinFolder: "Carpeta para la bóveda sincronizada",
  joinFolderDefault: "Ubicación predeterminada",
  chooseJoinFolder: "Elegir carpeta",
  useDefaultJoinFolder: "Usar predeterminada",
  retry: "Reintentar",
  cancel: "Cancelar transferencia",
  remove: "Quitar dispositivo",
  removeTitle: "¿Quitar este dispositivo?",
  removeMessage:
    "El dispositivo deja de sincronizarse con esta bóveda. Cada dispositivo conserva los datos que ya tiene.",
  recover: "Conservar esta copia como bóveda propia",
  recoverTitle: "¿Conservar esta copia como bóveda propia?",
  recoverMessage:
    "Usa esto solo si la computadora con la que se sincroniza este dispositivo ya no volverá a estar disponible. Este dispositivo deja de sincronizarse con tus otros dispositivos y conserva esta copia como su propia bóveda. Los cambios hechos en otros dispositivos ya no se sincronizarán con ella.",
  workingCopy: "Copiando la bóveda sincronizada a este dispositivo...",
  waitingCopy: "Esperando a que tenga su copia de la bóveda...",
  newCode: "Mostrar otro código",
  continueWithoutWaiting: "Continuar sin esperar",
  addedTitle: (device: string) => `Se añadió ${device}`,
  addedDescription: "Tus dispositivos ya se sincronizan entre sí",
  syncedDetail: "Sincronizado",
  versionDetail: (version: string) => `v${version}`,
  unreachableSince: (time: string) => `Sin conexión desde ${time}`,
  removed: "Dispositivo quitado.",
  revokedByCoordinator:
    "La computadora con la que se sincronizaba este dispositivo lo quitó de la sincronización. Su copia de la bóveda se queda en este dispositivo, pero ya no se sincroniza.",
  recovered: "Esta copia ahora es una bóveda propia en este dispositivo.",
  localBackup:
    "Cuando la bóveda sincronizada reemplaza la bóveda de este teléfono, Ganbaru guarda una copia de la reemplazada en Ajustes > Datos.",
  failed: "Falló la acción del dispositivo.",
  blockerChat: "Termina o detén el trabajo activo de Chat antes de mover la bóveda.",
  blockerTerminal: "Cierra las terminales de Chat en ejecución antes de mover la bóveda.",
  blockerFocus: "Termina o detén la sesión activa de Pomodoro antes de mover la bóveda.",
  blockerTransfer: "Termina o reintenta primero la transferencia actual de la bóveda.",
  thisDeviceNeedsUpdate: "Este dispositivo necesita una actualización antes de sincronizarse con una versión más reciente de Ganbaru.",
  otherDeviceNeedsUpdate: "El dispositivo o servidor con el que sincronizas necesita una actualización para funcionar con esta versión de Ganbaru.",
  incompatibleVersions:
    "Actualiza Ganbaru en ambos dispositivos antes de sincronizar o transferir datos. Sus formatos de datos son diferentes.",
  differentCoordinator:
    "Este dispositivo se sincroniza con otra computadora. Quítalo de la sincronización antes de conectarlo con una computadora diferente.",
  syncedVaultInactive:
    "Hay otra bóveda abierta en este dispositivo, así que la sincronización está en pausa. Vuelve a abrir la bóveda sincronizada para reanudarla.",
  coordinatorVaultInactive:
    "La computadora con la que se sincroniza este dispositivo tiene otra bóveda abierta. Abre allí la bóveda sincronizada y reintenta.",
  replacedVaultBackupFailed:
    "La bóveda sincronizada no se copió porque este dispositivo no tiene espacio para guardar una copia de su bóveda actual. Libera espacio y reintenta.",
  joinFolderNotEmpty: "La carpeta elegida no está vacía. Elige una carpeta vacía para la bóveda sincronizada.",
  joinFolderInsideVault:
    "La carpeta elegida está dentro de otra bóveda. Elige una carpeta fuera de cualquier bóveda para la bóveda sincronizada.",
  bundleRequestLimit:
    "Este dispositivo pidió la bóveda demasiadas veces en la última hora. Espera un rato y vuelve a intentarlo.",
  deviceKeyMissing:
    "Falta la clave de sincronización de este dispositivo en el llavero del sistema. Si este dispositivo se sincroniza, quítalo de la sincronización, restablece la sincronización en cada una de sus bóvedas, reinicia Ganbaru y vuelve a añadirlo.",
  identityResetMessage:
    "¿Empezar la sincronización de nuevo en este dispositivo? Tus datos se quedan aquí y las claves de su identidad anterior dejan de usarse, pero se quitan todos tus dispositivos que sincronizan esta bóveda y los proyectos compartidos quedan como copias personales. Al añadir este dispositivo a otro se copia aquí esa bóveda, así que los cambios que nunca envió quedan solo en la copia de la bóveda en uso.",
  identityResetDone: "Se restableció la sincronización; reinicia Ganbaru para crear una clave de sincronización nueva.",
  identityResetFailed: "No se pudo restablecer la sincronización",
  deviceKeyUnavailable:
    "No se pudo leer la clave de sincronización de este dispositivo desde el llavero del sistema. Desbloquea el llavero o vuelve a iniciar sesión y reintenta.",
  pairingDisabled:
    "Añadir dispositivos está desactivado en este dispositivo porque no se pudieron leer sus datos de dispositivos de sincronización guardados. Tu bóveda sigue funcionando aquí; reinicia la aplicación y, si continúa, vuelve a añadir el dispositivo.",
  androidServiceSlow:
    "Android está tardando demasiado en responder en este dispositivo. Espera un momento y reintenta.",
  coordinatorBusy:
    "La computadora con la que se sincroniza este dispositivo está atendiendo demasiadas conexiones en este momento. Espera un momento y reintenta.",
  unreachable:
    "Este dispositivo no pudo comunicarse con la computadora con la que se sincroniza. Mantén ambas aplicaciones abiertas en la misma red local y reintenta.",
  unknownError: "No se pudieron abrir los dispositivos.",
} as const satisfies MessageShape<typeof enSyncDevices>;
