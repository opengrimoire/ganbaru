//! The contexts Chat services run in.
//!
//! Each service function takes the narrowest context that reaches what it uses. [`ChatStore`]
//! reaches the vault and the change signals of Chat rows, on every platform.
//! [`ProviderSettings`] adds the provider configuration and secrets of this device,
//! [`Workspaces`] adds working folders and terminals, and [`AgentRuns`] adds the running agents.
//! A host builds all of them once from a [`ChatHost`], which names what only the host can do.

#[cfg(desktop)]
mod browser;
#[cfg(desktop)]
mod events;
#[cfg(desktop)]
mod prompts;

use super::authority_epoch::ChatAuthorityEpoch;
#[cfg(any(test, feature = "test-support", mobile))]
use super::live_execution::SharedRemoteLiveWork;
#[cfg(desktop)]
use super::{
    background::BackgroundJobs,
    internal_mcp::InternalMcpRegistry,
    live_execution::ChatLiveChanges,
    provider_files::ProviderFileState,
    provider_status::ProviderStatusWake,
    review::engine::ChatReviewRegistry,
    revocation::RevocationDrainWake,
    secrets::ChatSecretRegistry,
    settings_commands::ChatSettingsState,
    terminal::ChatTerminalRegistry,
    usage_summaries::UsageSummaryWake,
    workspace::{
        commands::ProjectWorkingFolderSelections, mutation::ChatWorkspaceMutationRegistry,
        observer::ChatWorkspaceObserverRegistry,
    },
};
#[cfg(desktop)]
pub use browser::{BrowserAction, BrowserReply, ChatBrowser, NoBrowser};
#[cfg(desktop)]
pub use events::{ChatEvent, ChatEvents, EventNotDelivered, NoChatEvents};
#[cfg(desktop)]
use ganbaru_chat::runtime::ChatRuntimeRegistry;
#[cfg(desktop)]
use ganbaru_chat_providers::ProviderDriverFactory;
use ganbaru_people::identity::LocalPerson;
use ganbaru_pomodoro::SharedFocusPhases;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::job_timer::JobTimer;
use ganbaru_vault::preferences::Preferences;
#[cfg(desktop)]
pub use prompts::{
    Choice, ChoicePrompt, ConfirmPrompt, NativePrompts, NoPrompts, PickKind, Picked, PromptAnswer,
};
use sqlx::SqlitePool;
#[cfg(desktop)]
use std::path::PathBuf;
use std::sync::Arc;

/// The device folders Chat keeps files in, besides the config directory of the vault access.
#[cfg(desktop)]
#[derive(Clone, Debug)]
pub struct ChatDirectories {
    /// Files that can be downloaded again.
    pub cache: PathBuf,
    /// Scratch folders and worktrees of this device.
    pub local_data: PathBuf,
    /// The folder a working-folder picker starts in, where the system names one.
    pub documents: Option<PathBuf>,
}

/// What a host supplies to run Chat.
pub struct ChatHost {
    pub vault: VaultAccess,
    pub person: LocalPerson,
    pub preferences: Preferences,
    pub focus: SharedFocusPhases,
    #[cfg(desktop)]
    pub directories: ChatDirectories,
    /// Opens the provider drivers that agents run on.
    #[cfg(desktop)]
    pub drivers: Arc<dyn ProviderDriverFactory>,
    /// Receives the change events of committed work.
    #[cfg(desktop)]
    pub events: Arc<dyn ChatEvents>,
    /// Asks the person at this device.
    #[cfg(desktop)]
    pub prompts: Arc<dyn NativePrompts>,
    /// Drives the browser tabs beside a conversation.
    #[cfg(desktop)]
    pub browser: Arc<dyn ChatBrowser>,
    /// Reaches the devices that execute work this one shows.
    #[cfg(mobile)]
    pub remote_live_work: Option<SharedRemoteLiveWork>,
}

/// Chat rows of the active vault and the signals that follow their changes.
#[derive(Clone)]
pub struct ChatStore(Arc<StoreParts>);

struct StoreParts {
    vault: VaultAccess,
    person: LocalPerson,
    preferences: Preferences,
    focus: SharedFocusPhases,
    authority: ChatAuthorityEpoch,
    scheduled_dispatch: JobTimer,
    #[cfg(desktop)]
    directories: ChatDirectories,
    #[cfg(desktop)]
    drivers: Arc<dyn ProviderDriverFactory>,
    #[cfg(desktop)]
    events: Arc<dyn ChatEvents>,
    #[cfg(desktop)]
    live_changes: ChatLiveChanges,
    #[cfg(desktop)]
    usage_wake: UsageSummaryWake,
    #[cfg(desktop)]
    provider_status_wake: ProviderStatusWake,
    #[cfg(desktop)]
    revocation_wake: RevocationDrainWake,
    #[cfg(desktop)]
    background: BackgroundJobs,
}

impl ChatStore {
    /// The active vault.
    pub fn vault(&self) -> &VaultAccess {
        &self.0.vault
    }

    /// The person who uses this vault.
    pub fn person(&self) -> &LocalPerson {
        &self.0.person
    }

    /// The preferences of the active vault.
    pub fn preferences(&self) -> &Preferences {
        &self.0.preferences
    }

    /// The Focus phases quiet periods follow.
    pub fn focus(&self) -> &SharedFocusPhases {
        &self.0.focus
    }

    /// The counter of authority changes on this device.
    pub fn authority(&self) -> &ChatAuthorityEpoch {
        &self.0.authority
    }

    /// The timer that sends scheduled messages when they are due. It runs on desktop, once its
    /// host starts it.
    pub fn scheduled_dispatch(&self) -> &JobTimer {
        &self.0.scheduled_dispatch
    }

    /// Opens the database a command names, see [`VaultAccess::authorize`]. The local person's
    /// Chat participant may be missing from it; commands use
    /// [`chat_pool`](super::command_support::chat_pool) instead.
    ///
    /// # Errors
    ///
    /// Fails when `db_url` is not the database this process selected, or cannot be opened.
    pub async fn connect(&self, db_url: impl AsRef<str>) -> Result<SqlitePool, String> {
        let vault = self.vault();
        vault.open(vault.authorize(db_url.as_ref())?).await
    }

    /// Runs `work` on the host's runtime. [`background::stop`](super::background::stop) waits
    /// for it.
    #[cfg(desktop)]
    pub fn spawn<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> tokio::task::JoinHandle<T> {
        let counted = self.background().count_task();
        self.vault().runtime().spawn(async move {
            let _counted = counted;
            work.await
        })
    }

    #[cfg(desktop)]
    pub fn directories(&self) -> &ChatDirectories {
        &self.0.directories
    }

    /// Opens the provider drivers of this host.
    #[cfg(desktop)]
    pub fn drivers(&self) -> &dyn ProviderDriverFactory {
        &*self.0.drivers
    }

    /// Tells the host about committed work.
    ///
    /// # Errors
    ///
    /// Fails when the host could not deliver the event. The work it reports stays committed.
    #[cfg(desktop)]
    pub fn emit(&self, event: ChatEvent<'_>) -> Result<(), EventNotDelivered> {
        self.0.events.emit(event)
    }

    #[cfg(desktop)]
    pub fn live_changes(&self) -> &ChatLiveChanges {
        &self.0.live_changes
    }

    #[cfg(desktop)]
    pub fn usage_wake(&self) -> &UsageSummaryWake {
        &self.0.usage_wake
    }

    #[cfg(desktop)]
    pub fn provider_status_wake(&self) -> &ProviderStatusWake {
        &self.0.provider_status_wake
    }

    #[cfg(desktop)]
    pub fn revocation_wake(&self) -> &RevocationDrainWake {
        &self.0.revocation_wake
    }

    #[cfg(desktop)]
    pub(crate) fn background(&self) -> &BackgroundJobs {
        &self.0.background
    }
}

/// The provider configuration, provider files, and agent secrets of this device.
#[cfg(desktop)]
#[derive(Clone)]
pub struct ProviderSettings(Arc<ProviderParts>);

#[cfg(desktop)]
struct ProviderParts {
    store: ChatStore,
    settings: ChatSettingsState,
    files: ProviderFileState,
    secrets: ChatSecretRegistry,
    prompts: Arc<dyn NativePrompts>,
}

#[cfg(desktop)]
impl ProviderSettings {
    pub fn store(&self) -> &ChatStore {
        &self.0.store
    }

    pub fn settings(&self) -> &ChatSettingsState {
        &self.0.settings
    }

    pub fn files(&self) -> &ProviderFileState {
        &self.0.files
    }

    pub fn secrets(&self) -> &ChatSecretRegistry {
        &self.0.secrets
    }

    pub fn prompts(&self) -> &dyn NativePrompts {
        &*self.0.prompts
    }
}

/// Working folders, their observers and reviews, terminals, and the browser beside them.
#[cfg(desktop)]
#[derive(Clone)]
pub struct Workspaces(Arc<WorkspaceParts>);

#[cfg(desktop)]
struct WorkspaceParts {
    store: ChatStore,
    selections: ProjectWorkingFolderSelections,
    mutations: ChatWorkspaceMutationRegistry,
    observers: ChatWorkspaceObserverRegistry,
    reviews: ChatReviewRegistry,
    terminals: ChatTerminalRegistry,
    prompts: Arc<dyn NativePrompts>,
    browser: Arc<dyn ChatBrowser>,
}

#[cfg(desktop)]
impl Workspaces {
    pub fn store(&self) -> &ChatStore {
        &self.0.store
    }

    pub fn selections(&self) -> &ProjectWorkingFolderSelections {
        &self.0.selections
    }

    pub fn mutations(&self) -> &ChatWorkspaceMutationRegistry {
        &self.0.mutations
    }

    pub fn observers(&self) -> &ChatWorkspaceObserverRegistry {
        &self.0.observers
    }

    pub fn reviews(&self) -> &ChatReviewRegistry {
        &self.0.reviews
    }

    pub fn terminals(&self) -> &ChatTerminalRegistry {
        &self.0.terminals
    }

    pub fn prompts(&self) -> &dyn NativePrompts {
        &*self.0.prompts
    }

    pub fn browser(&self) -> &dyn ChatBrowser {
        &*self.0.browser
    }
}

/// The agents this device runs, or on a phone the work other devices run for it.
#[derive(Clone)]
pub struct AgentRuns(Arc<RunParts>);

struct RunParts {
    store: ChatStore,
    #[cfg(desktop)]
    providers: ProviderSettings,
    #[cfg(desktop)]
    workspaces: Workspaces,
    #[cfg(desktop)]
    runtimes: ChatRuntimeRegistry,
    #[cfg(desktop)]
    internal_mcp: InternalMcpRegistry,
    #[cfg(any(test, feature = "test-support", mobile))]
    remote_live_work: Option<SharedRemoteLiveWork>,
}

impl AgentRuns {
    /// Composes Chat for `host`. Nothing runs until a caller starts it.
    pub fn new(host: ChatHost) -> Self {
        let store = ChatStore(Arc::new(StoreParts {
            vault: host.vault,
            person: host.person,
            preferences: host.preferences,
            focus: host.focus,
            authority: ChatAuthorityEpoch::default(),
            scheduled_dispatch: JobTimer::new("Chat scheduled message dispatch"),
            #[cfg(desktop)]
            directories: host.directories,
            #[cfg(desktop)]
            drivers: host.drivers,
            #[cfg(desktop)]
            events: host.events,
            #[cfg(desktop)]
            live_changes: ChatLiveChanges::default(),
            #[cfg(desktop)]
            usage_wake: UsageSummaryWake::default(),
            #[cfg(desktop)]
            provider_status_wake: ProviderStatusWake::default(),
            #[cfg(desktop)]
            revocation_wake: RevocationDrainWake::default(),
            #[cfg(desktop)]
            background: BackgroundJobs::default(),
        }));
        Self(Arc::new(RunParts {
            #[cfg(desktop)]
            providers: ProviderSettings(Arc::new(ProviderParts {
                store: store.clone(),
                settings: ChatSettingsState::default(),
                files: ProviderFileState::default(),
                secrets: ChatSecretRegistry::default(),
                prompts: Arc::clone(&host.prompts),
            })),
            #[cfg(desktop)]
            workspaces: Workspaces(Arc::new(WorkspaceParts {
                store: store.clone(),
                selections: ProjectWorkingFolderSelections::default(),
                mutations: ChatWorkspaceMutationRegistry::default(),
                observers: ChatWorkspaceObserverRegistry::default(),
                reviews: ChatReviewRegistry::default(),
                terminals: ChatTerminalRegistry::default(),
                prompts: host.prompts,
                browser: host.browser,
            })),
            #[cfg(desktop)]
            runtimes: ChatRuntimeRegistry::default(),
            #[cfg(desktop)]
            internal_mcp: InternalMcpRegistry::default(),
            #[cfg(mobile)]
            remote_live_work: host.remote_live_work,
            #[cfg(all(any(test, feature = "test-support"), desktop))]
            remote_live_work: None,
            store,
        }))
    }

    pub fn store(&self) -> &ChatStore {
        &self.0.store
    }

    #[cfg(desktop)]
    pub fn providers(&self) -> &ProviderSettings {
        &self.0.providers
    }

    #[cfg(desktop)]
    pub fn workspaces(&self) -> &Workspaces {
        &self.0.workspaces
    }

    /// The provider sessions running on this device.
    #[cfg(desktop)]
    pub fn runtimes(&self) -> &ChatRuntimeRegistry {
        &self.0.runtimes
    }

    /// The loopback tool endpoints of running threads.
    #[cfg(desktop)]
    pub fn internal_mcp(&self) -> &InternalMcpRegistry {
        &self.0.internal_mcp
    }

    /// The link to the devices that execute work, where this host has one.
    #[cfg(any(test, feature = "test-support", mobile))]
    pub fn remote_live_work(&self) -> Option<&SharedRemoteLiveWork> {
        self.0.remote_live_work.as_ref()
    }
}
