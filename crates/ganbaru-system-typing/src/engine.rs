//! The input method that writes the words.

use crate::focus::{Focus, Moved};
use crate::state::{KeyAction, State, TypingEvent};
use crate::{TypingError, address, wire};
use gio::glib::{self, ToVariant, Variant};
use gio::{DBusCallFlags, DBusConnection, DBusConnectionFlags, DBusMethodInvocation, DBusNodeInfo};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

const ENGINE_NAME: &str = "ganbaru-dictation";
const ENGINE_PATH: &str = "/org/freedesktop/IBus/Engine/GanbaruDictation";
const PROPERTIES_INTERFACE: &str = "org.freedesktop.DBus.Properties";
/// The service answers within milliseconds; the limit covers one that hangs.
const CALL_TIMEOUT_MS: i32 = 3_000;
/// How often and how many times the close asks whether the service saw the engine leave.
const LEAVE_POLL: Duration = Duration::from_millis(5);
const LEAVE_POLLS: u32 = 100;

type Events = Box<dyn Fn(TypingEvent) + Send + Sync>;

struct Shared {
    state: Mutex<State>,
    events: Events,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lose(&self) {
        let news = self.state().lose();
        if news {
            (self.events)(TypingEvent::Lost);
        }
    }
}

/// The input method of the session while it is open.
pub struct SystemTextInput {
    /// Carries the engine. The service forgets the engine when it closes.
    connection: DBusConnection,
    /// Outlives the engine, to bring back the input method of the user.
    control: DBusConnection,
    shared: Arc<Shared>,
    main_loop: glib::MainLoop,
    thread: Option<JoinHandle<()>>,
    /// The input method the user had.
    previous: Option<String>,
}

impl SystemTextInput {
    /// Becomes the input method of this desktop session, shown as `label` where the desktop lists
    /// them. `events` runs on a thread of the input and must return quickly. Blocks until the
    /// service answers.
    ///
    /// # Errors
    ///
    /// Fails when no service runs or when it refuses.
    pub fn open(
        label: &str,
        events: impl Fn(TypingEvent) + Send + Sync + 'static,
    ) -> Result<Self, TypingError> {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            events: Box::new(events),
        });
        let mut last = TypingError::Unavailable;
        for address in address::addresses() {
            let opened = connect(&address).and_then(|control| {
                serve(address, Arc::clone(&shared)).map(|served| (control, served))
            });
            match opened {
                Ok((control, (connection, main_loop, thread))) => {
                    let mut input = Self {
                        connection,
                        control,
                        shared,
                        main_loop,
                        thread: Some(thread),
                        previous: None,
                    };
                    input.take_over(label)?;
                    return Ok(input);
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    fn take_over(&mut self, label: &str) -> Result<(), TypingError> {
        self.previous = self.global_engine().filter(|name| name != ENGINE_NAME);
        call(
            &self.connection,
            "RegisterComponent",
            &wire::component(ENGINE_NAME, label),
        )?;
        self.set_global_engine(ENGINE_NAME)
    }

    /// The text that has the focus now.
    pub fn focus(&self) -> Focus {
        self.shared.state().focus()
    }

    /// Writes `commit` for good at the caret, and shows `pending` after it in place of the pending
    /// words of the last write.
    ///
    /// # Errors
    ///
    /// Writes nothing when the focus or the caret changed since `visit`. The pending words of the
    /// last write are part of the text then.
    pub fn write(&self, visit: u64, commit: &str, pending: &str) -> Result<(), Moved> {
        let mut state = self.shared.state();
        let shown = state.shows_pending();
        state.write(visit, commit, pending)?;
        // The lock keeps the order of a write and of a key that makes its words final.
        if !commit.is_empty() {
            if shown {
                emit(&self.connection, "UpdatePreeditText", &wire::preedit(""));
            }
            emit(&self.connection, "CommitText", &wire::commit(commit));
        }
        if !pending.is_empty() || (shown && commit.is_empty()) {
            emit(
                &self.connection,
                "UpdatePreeditText",
                &wire::preedit(pending),
            );
        }
        Ok(())
    }

    /// Shows `status` beside the caret, or hides it when it is empty.
    pub fn show_status(&self, status: &str) {
        emit(
            &self.connection,
            "UpdateAuxiliaryText",
            &wire::auxiliary(status),
        );
    }

    fn set_global_engine(&self, name: &str) -> Result<(), TypingError> {
        call(&self.control, "SetGlobalEngine", &(name,).to_variant()).map(drop)
    }

    /// The input method the session uses, when it has one.
    fn global_engine(&self) -> Option<String> {
        let reply = request(
            &self.control,
            wire::SERVICE_NAME,
            wire::SERVICE_PATH,
            PROPERTIES_INTERFACE,
            "Get",
            &(wire::SERVICE_INTERFACE, "GlobalEngine").to_variant(),
        )
        .ok()?;
        wire::read_engine_name(&reply.try_child_value(0)?)
    }

    /// Waits until the service handled the end of the connection `name`.
    fn wait_until_left(&self, name: &str) {
        for _ in 0..LEAVE_POLLS {
            let reply = request(
                &self.control,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                &(name,).to_variant(),
            );
            match reply.map(|reply| reply.get::<(bool,)>()) {
                Ok(Some((true,))) => std::thread::sleep(LEAVE_POLL),
                _ => return,
            }
        }
    }
}

impl Drop for SystemTextInput {
    fn drop(&mut self) {
        self.shared.state().closing = true;
        // An input method the user chose meanwhile stays.
        let restored = match self.global_engine() {
            Some(current) if current != ENGINE_NAME => Some(current),
            _ => self.previous.take(),
        };
        let name = self.connection.unique_name();
        let main_loop = self.main_loop.clone();
        // The loop can still be about to start, and quits only while it runs.
        self.main_loop.context().invoke(move || main_loop.quit());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = self.connection.close_sync(gio::Cancellable::NONE);
        // The service drops every input method when a registered one leaves, so the one of the user
        // comes back after that.
        if let Some(name) = name {
            self.wait_until_left(&name);
        }
        if let Some(restored) = restored
            && let Err(error) = self.set_global_engine(&restored)
        {
            eprintln!("[dictation] the input method {restored} did not come back: {error}");
        }
        let _ = self.control.close_sync(gio::Cancellable::NONE);
    }
}

fn request(
    connection: &DBusConnection,
    service: &str,
    path: &str,
    interface: &str,
    method: &str,
    arguments: &Variant,
) -> Result<Variant, TypingError> {
    connection
        .call_sync(
            Some(service),
            path,
            interface,
            method,
            Some(arguments),
            None,
            DBusCallFlags::NONE,
            CALL_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(|error| TypingError::Failed(format!("{method}: {}", error.message())))
}

fn call(
    connection: &DBusConnection,
    method: &str,
    arguments: &Variant,
) -> Result<Variant, TypingError> {
    request(
        connection,
        wire::SERVICE_NAME,
        wire::SERVICE_PATH,
        wire::SERVICE_INTERFACE,
        method,
        arguments,
    )
}

fn failed(error: &glib::Error) -> TypingError {
    TypingError::Failed(error.message().to_owned())
}

type Served = (DBusConnection, glib::MainLoop, JoinHandle<()>);

/// Connects to the service and answers its calls on a thread with its own main loop.
fn serve(address: String, shared: Arc<Shared>) -> Result<Served, TypingError> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let thread = std::thread::Builder::new()
        .name("system-typing".into())
        .spawn(move || {
            let context = glib::MainContext::new();
            let main_loop = glib::MainLoop::new(Some(&context), false);
            let served = context.with_thread_default(|| {
                let connection = attach(&address, &shared);
                let running = connection.is_ok();
                let message = connection.map(|connection| (connection, main_loop.clone()));
                if sender.send(message).is_ok() && running {
                    main_loop.run();
                }
            });
            if let Err(error) = served {
                eprintln!("[dictation] input method thread: {error}");
            }
        })
        .map_err(|error| TypingError::Failed(error.to_string()))?;
    match receiver.recv() {
        Ok(Ok((connection, main_loop))) => Ok((connection, main_loop, thread)),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(TypingError::Failed("its thread ended".into())),
    }
}

fn connect(address: &str) -> Result<DBusConnection, TypingError> {
    let connection = DBusConnection::for_address_sync(
        address,
        DBusConnectionFlags::AUTHENTICATION_CLIENT | DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None,
        gio::Cancellable::NONE,
    )
    // An address file can outlive its service.
    .map_err(|_| TypingError::Unavailable)?;
    connection.set_exit_on_close(false);
    Ok(connection)
}

/// Connects and offers the engine.
fn attach(address: &str, shared: &Arc<Shared>) -> Result<DBusConnection, TypingError> {
    let connection = connect(address)?;
    let closed = Arc::clone(shared);
    connection.connect_closed(move |_, _, _| closed.lose());

    let node = DBusNodeInfo::for_xml(wire::INTERFACES).map_err(|error| failed(&error))?;
    for (path, interface) in [
        (wire::FACTORY_PATH, wire::FACTORY_INTERFACE),
        (ENGINE_PATH, wire::ENGINE_INTERFACE),
        (ENGINE_PATH, wire::OBJECT_INTERFACE),
    ] {
        let info = node
            .lookup_interface(interface)
            .ok_or_else(|| TypingError::Failed(format!("{interface} is not described")))?;
        let (called, changed) = (Arc::clone(shared), Arc::clone(shared));
        connection
            .register_object(
                path,
                &info,
                move |connection, _, _, _, method, arguments, invocation| {
                    answer(&called, &connection, method, &arguments, invocation);
                },
                // `FocusId` asks for the client of each focus, `ActiveSurroundingText` for the text
                // before the caret.
                |_, _, _, _, _| true.to_variant(),
                move |_, _, _, _, property, value| {
                    if property == "ContentType"
                        && let Some((purpose, _hints)) = value.get::<(u32, u32)>()
                    {
                        changed.state().content_type(purpose);
                        (changed.events)(TypingEvent::FocusChanged);
                    }
                    true
                },
            )
            .map_err(|error| failed(&error))?;
    }
    Ok(connection)
}

fn answer(
    shared: &Shared,
    connection: &DBusConnection,
    method: &str,
    arguments: &Variant,
    invocation: DBusMethodInvocation,
) {
    let mut event = None;
    let mut reply = ().to_variant();
    match method {
        "CreateEngine" => match glib::variant::ObjectPath::try_from(ENGINE_PATH) {
            Ok(path) => reply = (path,).to_variant(),
            Err(error) => eprintln!("[dictation] input method path: {error}"),
        },
        "ProcessKeyEvent" => {
            let mut handled = false;
            if let Some((symbol, _code, state)) = arguments.get::<(u32, u32, u32)>() {
                let mut shared_state = shared.state();
                match shared_state.key(symbol, state) {
                    KeyAction::Pass => {}
                    KeyAction::Keep(words) => {
                        emit(connection, "UpdatePreeditText", &wire::preedit(""));
                        emit(connection, "CommitText", &wire::commit(&words));
                        event = Some(TypingEvent::FocusChanged);
                    }
                    KeyAction::Stop => {
                        handled = true;
                        event = Some(TypingEvent::Escape);
                    }
                }
            }
            reply = (handled,).to_variant();
        }
        "Enable" => emit(connection, "RequireSurroundingText", &().to_variant()),
        "FocusIn" => {
            shared.state().focus_in(None);
            event = Some(TypingEvent::FocusChanged);
        }
        "FocusInId" => {
            let client = arguments.try_child_get::<String>(1).ok().flatten();
            shared.state().focus_in(client.as_deref());
            event = Some(TypingEvent::FocusChanged);
        }
        "FocusOut" | "FocusOutId" => {
            shared.state().focus_out();
            event = Some(TypingEvent::FocusChanged);
        }
        "Reset" => {
            shared.state().leave();
            event = Some(TypingEvent::FocusChanged);
        }
        "SetSurroundingText" => {
            let text = arguments
                .try_child_value(0)
                .and_then(|value| wire::read_text(&value));
            let cursor = arguments.try_child_get::<u32>(1).ok().flatten();
            let anchor = arguments.try_child_get::<u32>(2).ok().flatten();
            if let (Some(text), Some(cursor), Some(anchor)) = (text, cursor, anchor) {
                shared.state().surrounding(&text, cursor, anchor);
            }
        }
        _ => {}
    }
    // The key reaches the app after this reply, so words that became final stand before it.
    invocation.return_value(Some(&reply));
    if matches!(method, "Disable" | "Destroy") {
        shared.lose();
    } else if let Some(event) = event {
        (shared.events)(event);
    }
}

fn emit(connection: &DBusConnection, signal: &str, arguments: &Variant) {
    let sent = connection.emit_signal(
        None,
        ENGINE_PATH,
        wire::ENGINE_INTERFACE,
        signal,
        Some(arguments),
    );
    if let Err(error) = sent {
        // A connection that closed reports the loss by itself.
        eprintln!("[dictation] {signal}: {}", error.message());
    }
}
