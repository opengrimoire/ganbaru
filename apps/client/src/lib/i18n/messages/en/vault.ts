export const vaultSetup = {
  welcomeHeadline: "Calendar-driven Pomodoro",
  film: {
    description:
      "A short animation of a day in the app: a long session is drawn in the calendar right before one already planned with the Creative Pomodoro, and the event panel opens on it. Picking the Thesis project from the University group gives the session the project's color and its Extended Pomodoro, so only the title is typed before saving. The two sessions share one Focus rail that carries one rhythm through both, so the second session's breaks move as the first one joins it and takes its project's rhythm. The first session runs through a break to its finish, the second carries on to complete the day, and both then sit among the week's other events as the view pulls back, where icons mark the repeating lunches, the sessions with music, and the meetings.",
    writeChapter: "Write chapter 3",
    reviewNotes: "Review notes",
    lunch: "Lunch",
    draftOutline: "Draft outline",
    readSources: "Read sources",
    teamMeeting: "Team meeting",
    problemSet: "Problem set",
    gym: "Gym",
    universityGroup: "University",
    healthGroup: "Health",
    personalGroup: "Personal",
    thesisProject: "Thesis",
    assignmentsProject: "Assignments",
  },
  language: {
    headline: "Choose your language",
    body: "You can change it later in Settings > Appearance.",
  },
  blocker: {
    mailTab: "Inbox",
    newTab: "New tab",
    yTab: (name: string) => `Home / ${name}`,
    blockedAs: (host: string, category: string) => `${host} is blocked as ${category}`,
    encouragement: "Stay strong and keep moving forward.",
    focusLeft: (time: string) => `${time} left in focus`,
    breakLeft: (time: string) => `${time} left in this break`,
    limitReached: (host: string, limit: string) => `${host} reached today's ${limit} limit`,
    limitReturn: (time: string) => `The limit is ${time} a day, come back tomorrow.`,
  },
  blocking: {
    headline: "No distractions while you work",
    sceneDescription:
      "A short animation of a Calendar event that runs the Pomodoro, above a laptop's browser and a phone. Bluedit is open in the browser until the event starts; then Ganbaru's block page replaces it, and Y typed into the address bar gets the same page. Egogram opened on the phone returns to the home screen with a notification, and so does each try after. When the event ends, Y opens in the browser and Egogram opens as usual.",
  },
  limits: {
    headline: "Shared limits on every device",
    sceneDescription:
      "A short animation of a social media limit of one hour a day and seven hours a week, with a bar for each. Time on Y in a laptop's browser fills part of both bars, then the Y tab is closed and Egogram on a phone fills the rest of the day, each named under the bars in its own color once it is used. When the hour is used up, Egogram returns to the home screen with a notification, and each time it is opened again it returns there at once. Back on the laptop, Y typed into a new tab opens Ganbaru's block page instead, and so does Bluedit.",
  },
  music: {
    headline: "Your playlists start automatically",
    sceneDescription:
      "A short animation of the playlist builder: a local track is added to the Work (focus) playlist, then a video from YouTube to Break (calm). In the Calendar, an event gets the Thesis project, which has no music of its own, and its Music section sets Work (focus) for focus and Break (calm) for short breaks. When the event's Pomodoro starts on its own, a notification shows a local track from Work (focus) playing automatically, and when the break starts, another shows the YouTube video from Break (calm).",
    phoneSceneDescription:
      "A short animation of the playlist builder: a local track is added to the Work (focus) playlist, then another to Break (calm). In the Calendar, an event gets the Thesis project, which has no music of its own, and its Music section sets Work (focus) for focus and Break (calm) for short breaks. When the event's Pomodoro starts on its own, a notification shows a track from Work (focus) playing automatically, and when the break starts, another shows the track from Break (calm).",
    playingNotice: (track: string, playlist: string) => `Playing ${track} from ${playlist}`,
  },
  projects: {
    headline: "Set defaults for each project",
    sceneDescription:
      "A short animation of the Calendar's options, which list every project, and of the Novel project's event defaults, opened from there, where the event name is set to Writing session, the duration to 2 hours, and the Pomodoro to Creative, the group's music is turned off, a playlist is picked for focus, short breaks, and long breaks, and the defaults are saved and closed. An event is then dragged out, and picking Novel for it gives it the project's color, the name Writing session, 2 hours, the Creative Pomodoro, and the three playlists.",
    project: "Novel",
    eventName: "Writing session",
    task: {
      outlinePlot: "Outline the plot",
      writeOpening: "Write the opening scene",
      buildCharacters: "Build character profiles",
      researchSetting: "Research the setting",
      draftChapter: "Write chapter 2",
      outlineScenes: "Outline the scenes",
      firstDraft: "Write the first draft",
    },
    status: {
      backlog: "Backlog",
      todo: "To do",
      inProgress: "In progress",
      inReview: "In review",
      blocked: "Blocked",
      done: "Done",
    },
  },
  profile: {
    headline: "Set up your profile",
  },
  ownProjects: {
    headline: "What are you working on?",
    ungrouped: "Projects without a group",
    projectPlaceholders: {
      thesis: "Project name (e.g. Thesis)",
      startup: "Project name (e.g. Startup)",
      novel: "Project name (e.g. Novel)",
      physics: "Project name (e.g. Physics II)",
      website: "Project name (e.g. Website)",
      japanese: "Project name (e.g. Learn Japanese)",
    },
    groupPlaceholders: {
      university: "Group name (e.g. University)",
      company: "Group name (e.g. Company)",
      personal: "Group name (e.g. Personal)",
    },
    createGroup: "Create a group of projects",
    save: "Save projects",
    removeProject: (project: string) => project ? `Remove ${project}` : "Remove project",
    removeGroup: (group: string) => group ? `Remove group ${group}` : "Remove group",
    saveFailed: "Some projects could not be saved, so try again.",
  },
  tasks: {
    headline: "Manage your projects and tasks",
    sceneDescription:
      "A short animation of the Novel project's List view. The task Write chapter 2 is typed into the bottom of the list and added, then expanded to add the subtasks Outline the scenes and Write the first draft. The task's status and its first subtask's are then set to In progress and the task's priority to High from their cells in the table.",
  },
  notes: {
    headline: "Notes for each project",
    sceneDescription:
      "A short animation of the Characters page in the Novel project's Notes, which starts with a line of text, the heading Open threads, and a bullet. Typing three number signs and a space on the next line turns it into the heading Llain's secret, and a paragraph is typed below it. A slash on the next line then opens the slash menu, a short query narrows it to Callout, and Callout is chosen to add the callout Decide what Llain saw at the station. Further down, a row named Finnar V. Llain is added to the page's Cast database and given the role Ally, then the database switches to its Board view, which shows a column for each role and scrolls sideways to the Ally column. Back at the top of the page, a right click on the first line opens its menu, where Quote under Paragraph turns the line into a quote. The pointer then rests on Characters in the top bar to list the project's notes and folders, and on the Worldbuilding folder to show the folder and notes inside it. A click on the side rail then opens the sidebar, where the same folder unfolds.",
    sceneDescriptionTouch:
      "A short animation of the Characters page in the Novel project's Notes, which starts with a line of text, the heading Open threads, and a bullet. Typing three number signs and a space on the next line turns it into the heading Llain's secret, and a paragraph is typed below it. A slash on the next line then opens the slash menu, a short query narrows it to Callout, and Callout is chosen to add the callout Decide what Llain saw at the station. Further down, a row named Finnar V. Llain is added to the page's Cast database and given the role Ally, then the database switches to its Board view, which shows a column for each role and scrolls sideways to the Ally column. Back at the top of the page, a long press on a word of the first line selects it and opens its menu, where Quote under Paragraph turns the line into a quote. Swiping the page to the right then uncovers the sidebar with the project's notes and folders, where tapping the Worldbuilding folder shows what is inside it, and swiping back returns to the page.",
    page: "Characters",
    quote: "Everyone in this book is hiding something.",
    quoteWord: "hiding",
    threads: "Open threads",
    bullet: "Unnde's letter goes missing",
    heading: "Llain's secret",
    paragraph: "Unnde and Dr. Moore grew up on the same street, and only Llain knows why they stopped talking.",
    slashQuery: "call",
    callout: "Decide what Llain saw at the station.",
    database: "Cast",
    name: "Name",
    role: "Role",
    roles: { lead: "Lead", villain: "Villain", ally: "Ally" },
    characters: {
      unnde: "Miss Unnde Rstanding",
      hiro: "Hiro",
      adrahma: "Adrahma Queen",
      anne: "Anne T. Aggonist",
      moore: "Dr. Platar Moore",
      llain: "Finnar V. Llain",
    },
    navigation: {
      chapters: "Chapters",
      research: "Research",
      worldbuilding: "Worldbuilding",
      plot: "Plot outline",
      style: "Style guide",
      timeline: "Timeline",
      maps: "Maps",
      glossary: "Glossary",
      oldTown: "Old town",
      station: "The station",
    },
  },
  quickNotes: {
    headline: "Write it down before it slips away",
    sceneDescription:
      "A short animation of Quick notes, opened from the Calendar, where a grocery list is pinned above notes tagged Quotes, Journal, and References, with flower photos to draw from, a new idea is typed, tagged Ideas, and given a rough wireframe sketch, and the Journal filter then shows only journal entries, where a new entry in the Journal color and background is titled with today's date and given a short voice recording before the panel closes.",
    notes: {
      kidlin: "“If you can write down a problem clearly, you've already solved half of it”.\n- Kidlin's Law.",
      flowers: "Flowers I want to draw",
      groceries: "Groceries for the week",
      journalYesterday: "Finished the report before lunch and took the afternoon off. I haven't felt this light in weeks.",
      dentist: "Call the dentist before Friday",
      dashboard: "Dashboard layout: a sidebar, three stats on top, and a chart below",
      journalEarlier: "Slept badly, but the morning run helped. Small steps.",
    },
    checklist: { eggs: "Eggs", bread: "Bread", tomatoes: "6 tomatoes" },
    referencesTag: "References",
  },
  chat: {
    headline: "Bring in AI only when you want it",
    sceneDescription:
      "A short animation of Chat in the Novel project. The sidebar opens from its rail to show the project's channels, and folds back. Opus is then mentioned in a question about what Llain knows about Unnde, and answers in the message's thread after reading chapter 2 and searching for Llain. A right click on the channel's tab then puts it in a new tab group named Writing, and the Characters tab joins the group from its own menu.",
    sceneDescriptionTouch:
      "A short animation of Chat in the Novel project. Swiping the page to the right uncovers the sidebar with the project's channels, and tapping the general channel returns to it. Opus is then mentioned in a question about what Llain knows about Unnde, and answers in the message's thread after reading chapter 2 and searching for Llain. The thread is then dragged closed, swiping the page to the left uncovers the tabs, and the Characters tab is held and dropped onto the channel's to make a tab group named Writing.",
    channel: "general",
    channels: { research: "research", coverArt: "cover-art" },
    tabGroup: "Writing",
    prompt: "read chapter 2 and tell me what Llain knows about Unnde.",
    searchQuery: "Llain",
    chapterPath: "chapters/02.md",
    reply:
      "In chapter 2, Llain sees Unnde leave the station with the letter, but he never tells Dr. Moore. That silence could set up their argument in chapter 3.",
  },
  websites: {
    headline: "Which websites distract you?",
  },
  apps: {
    headline: "Which apps distract you?",
    blockedApps: "Blocked apps",
    blockedAppsDescription: "Blocked in addition to the categories",
    exceptionsDescription: "Always available",
  },
  ownLimits: {
    headline: "Time limits shared across websites, apps, and devices",
    time: (hours: number, minutes: number) =>
      [hours > 0 ? `${hours} h` : "", minutes > 0 ? `${minutes} min` : ""].filter(Boolean).join(" "),
    timePerDay: (time: string) => `${time} a day`,
    timePerWeek: (time: string) => `${time} a week`,
    timeFor: (name: string) => `Daily time for ${name}`,
    weeklyTimeFor: (name: string) => `Weekly time for ${name}`,
    limitFor: (name: string) => `Limit for ${name}`,
    dailyTime: "Daily time",
    weeklyTime: "Weekly time",
    hours: "Hours",
    minutes: "Minutes",
    more: (unit: string) => `More ${unit.toLowerCase()}`,
    less: (unit: string) => `Fewer ${unit.toLowerCase()}`,
    newLimit: "New limit",
  },
  extension: {
    headline: "Install the extension to block websites",
    installed: "The extension is installed and connected.",
    notDetected: "The extension has not been detected yet.",
    disconnected: "The extension connected before, so open your browser to reconnect it.",
    checkAgain: "Check again",
    sceneDescription:
      "A short animation of a browser, where the address of the extensions page is pasted into a new tab from the address bar's menu, developer mode is turned on, the extension folder is dragged onto the page, the file manager is closed, and Ganbaru is turned on in the list of extensions.",
    scene: {
      title: "Extensions",
      newTab: "New tab",
      developerMode: "Developer mode",
      dropToInstall: "Drop to install",
      undo: "Undo",
      cut: "Cut",
      copy: "Copy",
      paste: "Paste",
      pasteAndGo: (address: string) => `Paste and go to ${address}`,
      delete: "Delete",
      selectAll: "Select all",
      manageSearch: "Manage search engines",
      showFullUrls: "Always show full URLs",
    },
  },
  musicTabs: {
    headline: "Play YouTube and Spotify in your browser",
    installFirst: "After you install the extension, turn on YouTube or Spotify music in it.",
    turnOn: "Turn on YouTube or Spotify music in the Ganbaru extension.",
    on: "YouTube and Spotify music are on.",
    onlyOn: {
      youtube: "YouTube music is on, and you can turn on Spotify music in the Ganbaru extension too.",
      spotify: "Spotify music is on, and you can turn on YouTube music in the Ganbaru extension too.",
    },
  },
  agents: {
    headline: "Use the AI agents you already have",
    listLabel: "AI agents on this computer",
    checkFailed: "Ganbaru could not check the AI agents on this computer.",
    setupFailed: "Ganbaru could not open the setup form.",
  },
  about: {
    headline: "Free and open source",
    body: "Your data stays on your devices and syncs directly between them, with no login, ads, or telemetry.\nApp and code are yours forever.",
    sceneDescription:
      "A short animation of Ganbaru's public source code repository in a browser, with its files and its AGPL 3.0 license in view. A click on Star stars the repository.",
  },
  stepProgress: (current: number, total: number) => `Step ${current} of ${total}`,
  licenseButton: "License (AGPL 3.0)",
  sourceCode: "Source code",
  sourceOpenError: "Could not open the source code. Visit github.com/opengrimoire/ganbaru in your browser.",
  continue: "Continue",
  openFailed: "Ganbaru could not open your vault; retry, or restart the app if this persists.",
  busy: "Your vault is busy finishing other work, so retry in a moment.",
  openFailedPairing:
    "Ganbaru could not open your vault because this computer's saved sync device data is damaged or comes from another version.",
  title: "Choose where to store your data",
  defaultLocation: "Default folder",
  useDefaultFolder: "Continue with the default folder",
  changeFolder: "Choose another folder",
  importFolder: "Import an existing folder",
  data: {
    illustrationDescription:
      "An illustration of the Ganbaru folder in a file manager, with folders for images and project files, the database that holds your calendar, tasks, and notes, and the file that names the folder.",
    home: "Home",
  },
} as const;

export const dataFolderError = {
  startup:
    "Can't open this folder. Choose another or import an existing one.",
  default:
    "Can't use the default folder. Check its permissions or choose another.",
  change:
    "Can't use this folder. Choose an empty or existing Ganbaru folder.",
  import:
    "Can't import this folder. Choose your previous Ganbaru folder.",
  backup: "Couldn't create a backup.",
  restore: "Couldn't restore this backup.",
  general: "Can't use this folder.",
  unknown: "Unknown folder error.",
  permission:
    "Can't access this folder. Check permissions or choose another.",
  database:
    "Can't open this folder's data. Restore a backup or choose another.",
  defaultNotValid:
    "The default folder contains other files. Move them or choose another folder.",
  folderNotEmpty:
    "This folder isn't empty. Choose an empty or existing Ganbaru folder.",
  missingMarker:
    "Can't identify this folder. Choose the main Ganbaru folder.",
  damagedMarker:
    "This folder's information is damaged. Restore a backup or choose another.",
  newerSchema:
    "This folder needs a newer app version. Update Ganbaru.",
  notGanbaruFolder:
    "Not a Ganbaru folder. Choose your previous app folder.",
  notFound:
    "Folder not found. Choose another or import an existing one.",
  openElsewhere:
    "This folder is open in another Ganbaru app. Close that app or choose another folder.",
  enrolledAndroidNewVault:
    "This phone syncs with other devices. Remove it from sync first, then start a new vault.",
  enrolledAndroid:
    "This phone syncs with other devices. Remove it from sync first, then restore.",
  anchorRollback:
    "This is the main device, and this copy would undo changes your other devices already follow. Make another device the main one or remove those devices, then restore.",
  lostDatabase:
    "This folder's data is missing, so it wasn't opened to avoid starting over empty. Choose another folder or import a copy.",
  lostDatabaseMobile:
    "Ganbaru's data on this phone is missing, so it wasn't opened to avoid starting over empty; restore a backup file or an earlier copy listed below, or start a new vault.",
} as const;

export const language = {
  preferenceLabel: "Display language",
  preferenceDescription: "Language of the menus, buttons, and messages",
  systemOption: "System language",
} as const;

export const syncDevices = {
  heading: "Devices",
  androidOnboardingTitle: "Connect this phone",
  networkAccessDescription:
    "Allow Ganbaru to receive connections from your phone on this network.",
  allowNetworkAccess: "Allow phone connection",
  networkAccessConfirmTitle: "Allow phone connection?",
  networkAccessConfirmMessage:
    "Your Linux firewall protects your computer from unwanted connections. Ganbaru needs its permission to sync your phone with this computer over your local network. Linux will ask for your password, which Ganbaru never sees or stores.",
  networkAccessNetworkConfirmMessage:
    "You allowed phone connections on another network that uses the same addresses as this one. Allow them on this network too? Linux will not ask for your password.",
  networkAccessNetworkConfirmation: "Your devices cannot connect until you allow this network",
  networkAccessRevokeTitle: "Remove local network access?",
  networkAccessRevokeMessage:
    "Your Linux firewall currently allows your devices to connect to Ganbaru on this local network. Linux will ask for your password to remove that permission. Ganbaru never sees or stores your password.",
  networkAccessRevokeAction: "Remove access",
  networkAccessHeading: "Local network access",
  networkAccessAllowed: "Allow your devices to connect to this computer",
  networkAccessNotRequired: "No firewall permission is required",
  networkAccessGranted: "Phone connections are allowed on this network.",
  networkAccessRevoked: "Phone connection access was removed.",
  networkAccessManual:
    "Ganbaru cannot request network access automatically on this Linux system",
  noDevices: "No other devices",
  anchorServer: "Server with a full copy",
  relayServer: "Encrypted server",
  syncSettings: "Sync settings",
  desktopDevice: "Desktop",
  androidDevice: "Phone",
  syncedDevices: "Synced devices",
  syncedDevicesDescription: "Devices that keep a copy of this vault up to date",
  addDevice: "Add device",
  computerCode: {
    show: "Show a code",
    enter: "enter one",
  },
  joinServer: "Already have your vault on a server? Enter its setup code",
  connectTitle: "Connect to",
  connectTitleYour: "Connect to your",
  computerSteps: {
    open: "On your other computer, open",
    copy: "Choose another computer, then copy its code",
    install: "Install Ganbaru on your computer",
    installOther: "Install Ganbaru on the other computer",
    goTo: "Go to",
    goToThere: "There, go to",
    enterThisCode: "Choose another computer, then enter this code",
  },
  phoneSteps: {
    install: "Install Ganbaru on your phone",
  },
  codePlaceholder: "Code",
  codeInvalid: "That code is not valid. Copy a new code from the other computer and try again.",
  codeExpired: "That code has expired. Get a new code from the other computer and try again.",
  connectAction: "Connect",
  connectingAction: "Connecting…",
  copyCode: "Copy code",
  codeCopied: "Code copied",
  copyCodeFailed: "The code could not be copied.",
  enrollmentCode: "Confirmation code",
  enrollmentApprove: "Approve",
  enrollmentDecline: "Decline",
  enrollmentWaitingTitle: "Confirm on your other device",
  enrollmentDeclined: "The other computer declined this device. Get a new code there and try again.",
  enrollmentUnanswered:
    "The other computer did not approve this device in time. Keep its code open, then try again.",
  enrollmentBusy: "Another device is waiting for approval on the other computer. Wait until it is answered, then try again.",
  enrollmentReplaced: "The other computer created a new code. Use the new code to try again.",
  enrollmentGone: "That device stopped waiting for approval.",
  qrAlt: "QR code to add a device",
  refreshesIn: (time: string) => `Code refreshes in ${time}`,
  refreshingCode: "Refreshing code...",
  scanQr: "Scan desktop QR code",
  cameraAllow: "Use camera",
  cameraStarting: "Starting camera",
  cameraFailed: "The camera could not start.",
  codeMode: {
    scan: "Scan",
    paste: "paste",
    pairingCode: "the code",
    serverCode: "the code it shows",
  },
  skipForNow: "Skip for now",
  skipNotice: "Your data won't have a copy anywhere else until you set up sync or a backup in Settings > Data.",
  skipNoticeAcknowledge: "I understand",
  continue: "Continue",
  connectTabs: {
    phone: "your phone",
    phoneComputer: "computer",
    phoneServer: "server",
    phoneServerLead: "a",
    computer: "another computer",
    server: "a server",
  },
  serverConnect: {
    outcome: "This computer joins the server's vault in a new folder.",
    startOutcome: "If the server is new, it gets a copy of this vault. If it already has one, this computer joins that vault in a new folder.",
    scan: "Scan server QR code",
    codeLabel: "Server setup code",
    useKit: "Use the recovery kit instead",
    kitPrompt: "Refused by the server?",
    kitLabel: "Recovery kit code",
    kitDialogTitle: "Use the recovery kit",
    kitDialogMessage: "Enter the code from the recovery kit you saved. It lets this phone join even if the server refused it.",
    kitAdded: "Recovery kit added.",
    removeKit: "Remove",
    errors: {
      code: "The server refused this setup code. Print a new one on the server, then try again.",
      kit: "This recovery kit code is mistyped. Check each group.",
      rejected: "The server refused this recovery kit. It may belong to another vault.",
      joinRejected: "The server refused to add this device. Try again with your recovery kit.",
      waiting: "The server adds this device once the vault's main device is online. Open Ganbaru on your other devices, then try again with the same code.",
      notEnrolled: "The vault on this server has not added this device yet. Try again in a moment.",
      noVault: "This server runs no vault yet. Add it from a desktop that has the vault first.",
      alreadyOpen: "This vault is already open on this device.",
      wrongKit: "This recovery kit does not belong to the vault on this server. Check the kit and the setup code.",
      unreachable: "This device could not reach the server. Check that it is running, and if it has a firewall, allow its port (43823 by default) from this network.",
      failed: "This device could not connect to the server. Check that the server is running, then try again with a new setup code.",
    },
  },
  copyHere: "Copy vault to this device",
  copyHereDescription: "Copy the synced vault here to start syncing this device.",
  copied: "The synced vault is now on this device.",
  copyInProgress: "The synced vault is already being copied to this device.",
  firstCopyTitle: "Copy the synced vault to this device?",
  firstCopyAndroid:
    "The synced vault replaces this phone's vault, whose data cannot be merged with it. Ganbaru keeps a backup of the replaced vault on this phone, which you can export or delete in Settings > Data.",
  firstCopyDesktop:
    "Ganbaru copies the synced vault into its own folder on this computer. Your current vault stays as it is and remains in the vault list.",
  firstCopyConfirm: "Copy vault",
  joinFolder: "Folder for the synced vault",
  joinFolderDefault: "Default location",
  chooseJoinFolder: "Choose folder",
  useDefaultJoinFolder: "Use default",
  retry: "Retry",
  cancel: "Cancel transfer",
  remove: "Remove device",
  removeTitle: "Remove this device?",
  removeMessage:
    "The device stops syncing with this vault. Each device keeps the data it already has.",
  recover: "Keep this copy as its own vault",
  recoverTitle: "Keep this copy as its own vault?",
  recoverMessage:
    "Use this only if the computer this device syncs through is gone for good. This device stops syncing with your other devices and keeps this copy as its own vault. Changes made elsewhere will no longer sync with it.",
  workingCopy: "Copying the synced vault to this device...",
  waitingCopy: "Waiting for its copy of the vault...",
  newCode: "Show a new code",
  continueWithoutWaiting: "Continue without waiting",
  addedTitle: (device: string) => `${device} was added`,
  addedDescription: "Your devices now sync with each other",
  syncedDetail: "Synced",
  versionDetail: (version: string) => `v${version}`,
  unreachableSince: (time: string) => `Not reachable since ${time}`,
  removed: "Device removed.",
  revokedByCoordinator:
    "This device was removed from sync by the computer it synced through. Its copy of the vault stays on this device but no longer syncs.",
  recovered: "This copy is now a vault of its own on this device.",
  localBackup:
    "When the synced vault replaces this phone's vault, Ganbaru keeps a backup of the replaced one in Settings > Data.",
  failed: "The device action failed.",
  blockerChat: "Finish or stop active Chat work before moving the vault.",
  blockerTerminal: "Close running Chat terminals before moving the vault.",
  blockerFocus: "Finish or stop the active Pomodoro session before moving the vault.",
  blockerTransfer: "Finish or retry the current vault transfer first.",
  thisDeviceNeedsUpdate: "This device needs an update before it can sync with a newer version of Ganbaru.",
  otherDeviceNeedsUpdate: "The device or server you are syncing with needs an update to work with this version of Ganbaru.",
  incompatibleVersions:
    "Update Ganbaru on both devices before syncing or transferring data. Their data formats are different.",
  differentCoordinator:
    "This device syncs through another computer. Remove it from sync before connecting to a different computer.",
  syncedVaultInactive:
    "Another vault is open on this device, so sync is paused. Open the synced vault again to resume.",
  coordinatorVaultInactive:
    "The computer this device syncs through has another vault open. Open the synced vault there, then retry.",
  replacedVaultBackupFailed:
    "The synced vault was not copied because this device has no room to keep a backup of its current vault. Free some storage, then retry.",
  joinFolderNotEmpty: "The chosen folder is not empty. Choose an empty folder for the synced vault.",
  joinFolderInsideVault:
    "The chosen folder is inside another vault. Choose a folder outside any vault for the synced vault.",
  bundleRequestLimit:
    "This device asked for the vault too many times in the last hour. Wait a while, then try again.",
  deviceKeyMissing:
    "This device's sync key is missing from the system keyring. If this device syncs, remove it from sync, reset sync in each of its vaults, restart Ganbaru, then add it again.",
  identityResetMessage:
    "Start sync over on this device? Your data stays here and the keys of its old identity go unused, but every device of yours that syncs this vault is removed and shared projects stay as personal copies. Adding this device to another one copies that vault here, so changes it never sent stay only in the backup of the vault in use.",
  identityResetDone: "Sync was reset; restart Ganbaru to create a new sync key.",
  identityResetFailed: "Sync could not be reset",
  deviceKeyUnavailable:
    "This device's sync key could not be read from the system keyring. Unlock the keyring or sign in again, then retry.",
  pairingDisabled:
    "Adding devices is off on this device because its saved sync device data could not be read. Your vault still works here; restart the app, and if this persists, add the device again.",
  androidServiceSlow:
    "Android is taking too long to respond on this device. Wait a moment, then retry.",
  coordinatorBusy:
    "The computer this device syncs through is handling too many connections right now. Wait a moment, then retry.",
  unreachable:
    "This device could not reach the computer it syncs through. Keep both apps open on the same local network, then retry.",
  unknownError: "Devices could not open.",
} as const;
