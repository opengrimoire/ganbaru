//! The bridge with a slow service: a service runtime on one side, the interface on the other.

use super::bridge::Bridge;
use super::changes::{ChangeSink, Changes, ThreadChange};
use super::exit::{ExitCause, ExitOwner, Held, PendingSave};
use super::load::Load;
use super::prompts::{PromptDesk, PromptSender, Question, QuestionId, prompt_channel};
use crate::test_support::{let_services_run, service_runtime, wait_until};
use ganbaru_chat_contracts::models::ChatChangeNotification;
use ganbaru_chat_contracts::models::ChatThreadId;
use ganbaru_chat_services::context::{
    ChatEvent, ChatEvents, Choice, ChoicePrompt, ConfirmPrompt, NativePrompts, PickKind, Picked,
};
use ganbaru_peers::host::{PeersEvent, PeersEvents};
use gpui_kit::{AppContext, Context, Entity, TestAppContext};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

thread_local! {
    static QUITS: Cell<usize> = const { Cell::new(0) };
}

/// Sets its flag when the work that owns it ends or is aborted.
struct OnEnd(Arc<AtomicBool>);

impl Drop for OnEnd {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[gpui_kit::test]
fn a_dropped_read_is_aborted(cx: &mut TestAppContext) {
    let runtime = service_runtime().expect("start a runtime");
    let bridge = Bridge::new(runtime.handle().clone());
    let started = Arc::new(AtomicBool::new(false));
    let ended = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let read = cx.update(|cx| {
        let (started, end, finished) = (started.clone(), OnEnd(ended.clone()), finished.clone());
        bridge.read(cx, async move {
            let _end = end;
            started.store(true, Ordering::SeqCst);
            std::future::pending::<()>().await;
            finished.store(true, Ordering::SeqCst);
            Ok::<_, String>(())
        })
    });
    wait_until(&runtime, cx, "the read", |_| started.load(Ordering::SeqCst));
    drop(read);
    wait_until(&runtime, cx, "the abort", |_| ended.load(Ordering::SeqCst));
    assert!(!finished.load(Ordering::SeqCst));
}

#[gpui_kit::test]
fn a_read_that_panics_is_an_error(cx: &mut TestAppContext) {
    let runtime = service_runtime().expect("start a runtime");
    let bridge = Bridge::new(runtime.handle().clone());
    let answer = Rc::new(RefCell::new(None));
    cx.update(|cx| {
        let read = bridge.read::<(), String>(cx, async { panic!("expected by this test") });
        let answer = answer.clone();
        cx.spawn(async move |_| *answer.borrow_mut() = Some(read.await))
            .detach();
    });
    wait_until(&runtime, cx, "the answer", |_| answer.borrow().is_some());
    assert_eq!(
        answer.borrow_mut().take(),
        Some(Err(super::WorkError::Stopped))
    );
}

struct Page {
    content: Load<&'static str, &'static str>,
}

impl Page {
    fn open(
        &mut self,
        bridge: &Bridge,
        id: &'static str,
        gate: oneshot::Receiver<()>,
        cx: &mut Context<Self>,
    ) {
        Load::start(
            self,
            |page| &mut page.content,
            id,
            bridge,
            async move {
                gate.await.map_err(|_| "the gate went away".to_owned())?;
                Ok::<_, String>(id)
            },
            cx,
        );
    }
}

#[gpui_kit::test]
fn a_late_result_does_not_replace_a_newer_target(cx: &mut TestAppContext) {
    let runtime = service_runtime().expect("start a runtime");
    let bridge = Bridge::new(runtime.handle().clone());
    let page = cx.update(|cx| {
        cx.new(|_| Page {
            content: Load::Idle,
        })
    });
    let (open_first, first) = oneshot::channel();
    let (open_second, second) = oneshot::channel();
    page.update(cx, |page, cx| page.open(&bridge, "first", first, cx));
    // The read of the first page ends before the view moves on, so its result waits for the
    // interface.
    open_first.send(()).expect("the first read waits");
    let_services_run(&runtime);
    page.update(cx, |page, cx| page.open(&bridge, "second", second, cx));
    cx.run_until_parked();
    page.read_with(cx, |page, _| {
        assert_eq!(page.content.target(), Some(&"second"));
        assert_eq!(page.content.value(), None);
    });
    open_second.send(()).expect("the second read waits");
    wait_until(&runtime, cx, "the second page", |cx| {
        page.read_with(cx, |page, _| page.content.value() == Some(&"second"))
    });
}

#[gpui_kit::test]
fn a_reload_keeps_the_old_value_visible(cx: &mut TestAppContext) {
    let runtime = service_runtime().expect("start a runtime");
    let bridge = Bridge::new(runtime.handle().clone());
    let page = cx.update(|cx| {
        cx.new(|_| Page {
            content: Load::Ready {
                target: "one",
                value: "old",
            },
        })
    });
    let (open, gate) = oneshot::channel();
    page.update(cx, |page, cx| page.open(&bridge, "one", gate, cx));
    page.read_with(cx, |page, _| assert_eq!(page.content.value(), Some(&"old")));
    drop(open);
    wait_until(&runtime, cx, "the error", |cx| {
        page.read_with(cx, |page, _| matches!(page.content, Load::Failed { .. }))
    });
}

#[gpui_kit::test]
fn a_value_that_changes_all_the_time_still_arrives(cx: &mut TestAppContext) {
    struct Counter {
        count: Load<(), usize>,
    }

    let runtime = service_runtime().expect("start a runtime");
    let bridge = Bridge::new(runtime.handle().clone());
    let counter = cx.update(|cx| cx.new(|_| Counter { count: Load::Idle }));
    let mut gates = Vec::new();
    // Every change of the value asks again while the first read runs.
    for number in 1..=3 {
        let (open, gate) = oneshot::channel::<()>();
        gates.push(open);
        counter.update(cx, |counter, cx| {
            let work = async move {
                gate.await.map_err(|error| error.to_string())?;
                Ok::<_, String>(number)
            };
            Load::start(counter, |counter| &mut counter.count, (), &bridge, work, cx);
        });
    }
    let last = gates.pop().expect("the last read");
    gates
        .remove(0)
        .send(())
        .expect("the first read still waits");
    wait_until(&runtime, cx, "the first value", |cx| {
        counter.read_with(cx, |counter, _| counter.count.value() == Some(&1))
    });
    counter.read_with(cx, |counter, _| {
        assert!(matches!(counter.count, Load::Loading { .. }));
    });
    last.send(()).expect("the last read waits");
    wait_until(&runtime, cx, "the last value", |cx| {
        counter.read_with(cx, |counter, _| {
            matches!(counter.count, Load::Ready { value: 3, .. })
        })
    });
}

#[gpui_kit::test]
fn a_write_outlives_the_view_that_started_it(cx: &mut TestAppContext) {
    struct Editor {
        _save: gpui_kit::Task<Result<(), super::WorkError<String>>>,
    }

    let runtime = service_runtime().expect("start a runtime");
    let bridge = Bridge::new(runtime.handle().clone());
    let written = Arc::new(AtomicBool::new(false));
    let (open, gate) = oneshot::channel::<()>();
    let editor = cx.update(|cx| {
        let written = written.clone();
        let save = bridge.write(cx, async move {
            gate.await.map_err(|error| error.to_string())?;
            written.store(true, Ordering::SeqCst);
            Ok(())
        });
        cx.new(|_| Editor { _save: save })
    });
    drop(editor);
    cx.update(|_| {});
    cx.run_until_parked();
    open.send(()).expect("the write still waits");
    wait_until(&runtime, cx, "the write", |_| {
        written.load(Ordering::SeqCst)
    });
}

#[gpui_kit::test]
fn a_burst_of_events_causes_few_updates(cx: &mut TestAppContext) {
    const EVENTS: u64 = 10_000;
    let sink = ChangeSink::default();
    let updates = Rc::new(RefCell::new(Vec::<Changes>::new()));
    let _delivery = cx.update(|cx| {
        let updates = updates.clone();
        sink.0
            .clone()
            .deliver(cx, move |batch, _| updates.borrow_mut().push(batch))
    });
    let thread = ChatThreadId::new("thread-1").expect("a thread id");
    let (sender, service_thread) = (sink.clone(), thread.clone());
    // The service thread ends before the interface runs: the test scheduler refuses a wake-up from
    // another thread.
    std::thread::spawn(move || {
        for sequence in 1..=EVENTS {
            let change = ChatChangeNotification {
                thread_id: service_thread.clone(),
                sequence,
                since_sequence: sequence,
                revision: sequence,
                changed_projection_keys: Vec::new(),
            };
            ChatEvents::emit(&sender, ChatEvent::ThreadChanged(&change))
                .expect("the inbox takes it");
        }
        PeersEvents::emit(
            &sender,
            PeersEvent::RowsApplied(&["notes_pages".to_owned()]),
        );
    })
    .join()
    .expect("the service thread ends");
    cx.run_until_parked();
    assert_eq!(updates.borrow().len(), 1);
    assert_eq!(
        updates.borrow()[0].threads.get(&thread),
        Some(&ThreadChange {
            since_sequence: 1,
            sequence: EVENTS,
        })
    );
    assert!(updates.borrow()[0].synced_tables.contains("notes_pages"));
    // Notices within the frame after a delivery wait for the next frame together.
    for _ in 0..EVENTS {
        PeersEvents::emit(&sink, PeersEvent::CollaborationChanged);
        cx.run_until_parked();
    }
    assert_eq!(updates.borrow().len(), 1);
    cx.executor().advance_clock(Duration::from_millis(16));
    cx.run_until_parked();
    assert_eq!(updates.borrow().len(), 2);
    assert!(updates.borrow()[1].collaboration);
}

fn confirm_prompt() -> ConfirmPrompt {
    ConfirmPrompt {
        title: "Trust this folder?".to_owned(),
        message: "The agent asks for it.".to_owned(),
        allow_label: "Trust".to_owned(),
        cancel_label: "Cancel".to_owned(),
    }
}

fn choice_prompt() -> ChoicePrompt {
    ChoicePrompt {
        title: "Run this command?".to_owned(),
        message: "The agent asks for it.".to_owned(),
        accept_label: "Run".to_owned(),
        decline_label: "Skip".to_owned(),
        cancel_label: "Cancel".to_owned(),
    }
}

/// Asks one question of each kind from a service thread and keeps the answers.
struct Asked {
    confirm: tokio::task::JoinHandle<Option<bool>>,
    choose: tokio::task::JoinHandle<Option<Choice>>,
}

fn ask_both(runtime: &Runtime, cx: &mut TestAppContext) -> (Asked, Entity<PromptDesk>) {
    let (sender, receiver) = prompt_channel();
    let desk = cx.update(|cx| PromptDesk::new(receiver, cx));
    let sender: Arc<PromptSender> = Arc::new(sender);
    let first = sender.clone();
    let confirm = runtime.spawn(async move { first.confirm(confirm_prompt()).await });
    wait_until(runtime, cx, "the first question", |cx| {
        desk.read_with(cx, |desk, _| {
            matches!(desk.current(), Some((_, Question::Confirm { .. })))
        })
    });
    let choose = runtime.spawn(async move { sender.choose(choice_prompt()).await });
    (Asked { confirm, choose }, desk)
}

fn shown(desk: &Entity<PromptDesk>, cx: &mut TestAppContext) -> QuestionId {
    desk.read_with(cx, |desk, _| desk.current().expect("an open question").0)
}

#[gpui_kit::test]
fn questions_are_answered_in_order(cx: &mut TestAppContext) {
    let runtime = service_runtime().expect("start a runtime");
    let (asked, desk) = ask_both(&runtime, cx);
    let first = shown(&desk, cx);
    desk.update(cx, |desk, cx| desk.confirm(first, true, cx));
    assert_eq!(
        runtime.block_on(asked.confirm).expect("an answer"),
        Some(true)
    );
    wait_until(&runtime, cx, "the second question", |cx| {
        desk.read_with(cx, |desk, _| {
            matches!(desk.current(), Some((_, Question::Choose { .. })))
        })
    });
    let second = shown(&desk, cx);
    // A click on the dialog of the first question arrives too late and answers nothing.
    desk.update(cx, |desk, cx| desk.choose(first, Choice::Accept, cx));
    desk.update(cx, |desk, cx| desk.choose(second, Choice::Decline, cx));
    assert!(matches!(
        runtime.block_on(asked.choose).expect("an answer"),
        Some(Choice::Decline)
    ));
}

#[gpui_kit::test]
fn a_closed_dialog_and_a_closed_desk_refuse(cx: &mut TestAppContext) {
    let runtime = service_runtime().expect("start a runtime");
    let (asked, desk) = ask_both(&runtime, cx);
    let first = shown(&desk, cx);
    desk.update(cx, |desk, cx| desk.refuse(first, cx));
    assert_eq!(runtime.block_on(asked.confirm).expect("an answer"), None);
    desk.update(cx, |desk, cx| desk.close(cx));
    cx.run_until_parked();
    assert!(runtime.block_on(asked.choose).expect("an answer").is_none());
}

#[gpui_kit::test]
fn a_closed_desk_ends_an_open_picker_and_an_opened_one_asks_again(cx: &mut TestAppContext) {
    let runtime = service_runtime().expect("start a runtime");
    let (sender, receiver) = prompt_channel();
    let sender = Arc::new(sender);
    let desk = cx.update(|cx| PromptDesk::new(receiver, cx));
    let pick = |sender: Arc<PromptSender>| {
        runtime.spawn(async move { sender.pick("Open".to_owned(), PickKind::File).await })
    };
    let first = pick(sender.clone());
    wait_until(&runtime, cx, "the picker", |cx| cx.did_prompt_for_paths());
    desk.update(cx, |desk, cx| desk.close(cx));
    cx.run_until_parked();
    assert!(matches!(
        runtime.block_on(first).expect("an answer"),
        Picked::Unanswered
    ));
    desk.update(cx, |desk, cx| desk.open(cx));
    let asker = sender.clone();
    let _asked = runtime.spawn(async move { asker.confirm(confirm_prompt()).await });
    wait_until(&runtime, cx, "a question", |cx| {
        desk.read_with(cx, |desk, _| desk.current().is_some())
    });
}

struct ExitTest {
    runtime: Runtime,
    bridge: Bridge,
    asked: Asked,
    exit: Entity<ExitOwner>,
}

fn exit_test(cx: &mut TestAppContext) -> ExitTest {
    QUITS.set(0);
    let runtime = service_runtime().expect("start a runtime");
    let bridge = Bridge::new(runtime.handle().clone());
    let (asked, desk) = ask_both(&runtime, cx);
    let exit = cx.update(|cx| {
        cx.new(|_| ExitOwner::new(bridge.clone(), desk, |_| QUITS.set(QUITS.get() + 1)))
    });
    ExitTest {
        runtime,
        bridge,
        asked,
        exit,
    }
}

#[gpui_kit::test]
fn the_exit_waits_for_the_last_write_and_not_for_a_question(cx: &mut TestAppContext) {
    let test = exit_test(cx);
    let (open, gate) = oneshot::channel::<()>();
    let gate = RefCell::new(Some(gate));
    let saves = Arc::new(AtomicUsize::new(0));
    let _surface = test.exit.read_with(cx, |exit, _| {
        let (bridge, saves) = (test.bridge.clone(), saves.clone());
        exit.save_before(move |cx| {
            if let Some(gate) = gate.borrow_mut().take() {
                let saves = saves.clone();
                bridge
                    .write(cx, async move {
                        let _ = gate.await;
                        saves.fetch_add(1, Ordering::SeqCst);
                        Ok::<_, String>(())
                    })
                    .detach();
            }
            PendingSave::Started
        })
    });
    test.exit.update(cx, |exit, cx| {
        exit.request(ExitCause::Person, cx);
        exit.request(ExitCause::System, cx);
    });
    cx.run_until_parked();
    assert_eq!(QUITS.get(), 0);
    assert_eq!(
        test.runtime
            .block_on(test.asked.confirm)
            .expect("an answer"),
        None
    );
    let refused = Rc::new(Cell::new(false));
    cx.update(|cx| {
        let late = test.bridge.write(cx, async { Ok::<_, String>(()) });
        let refused = refused.clone();
        cx.spawn(async move |_| refused.set(late.await == Err(super::WorkError::Closing)))
            .detach();
    });
    cx.run_until_parked();
    assert!(refused.get());
    open.send(()).expect("the save still waits");
    wait_until(&test.runtime, cx, "the exit", |_| QUITS.get() > 0);
    assert_eq!(QUITS.get(), 1);
    assert_eq!(saves.load(Ordering::SeqCst), 1);
}

#[gpui_kit::test]
fn a_held_edit_stops_the_person_and_not_the_system(cx: &mut TestAppContext) {
    let test = exit_test(cx);
    let surface = test.exit.read_with(cx, |exit, _| {
        exit.save_before(|_| PendingSave::Held("This link has no address.".into()))
    });
    test.exit
        .update(cx, |exit, cx| exit.request(ExitCause::Person, cx));
    cx.run_until_parked();
    assert_eq!(QUITS.get(), 0);
    test.exit.update(cx, |exit, cx| {
        assert_eq!(
            exit.held(),
            Some(&Held::Edit("This link has no address.".into()))
        );
        exit.dismiss_held(cx);
        exit.request(ExitCause::System, cx);
    });
    wait_until(&test.runtime, cx, "the exit", |_| QUITS.get() == 1);
    drop(surface);
}

#[gpui_kit::test]
fn a_failed_last_save_keeps_the_app_open_for_the_person(cx: &mut TestAppContext) {
    let test = exit_test(cx);
    let _surface = test.exit.read_with(cx, |exit, _| {
        let bridge = test.bridge.clone();
        exit.save_before(move |cx| {
            bridge
                .write(cx, async { Err::<(), _>("the disk is full".to_owned()) })
                .detach();
            PendingSave::Started
        })
    });
    test.exit
        .update(cx, |exit, cx| exit.request(ExitCause::Person, cx));
    wait_until(&test.runtime, cx, "the message", |cx| {
        test.exit
            .read_with(cx, |exit, _| exit.held() == Some(&Held::SaveFailed))
    });
    assert_eq!(QUITS.get(), 0);
    assert!(!test.exit.read_with(cx, |exit, _| exit.is_ending()));
    let retried = Rc::new(Cell::new(false));
    cx.update(|cx| {
        let write = test.bridge.write(cx, async { Ok::<_, String>(()) });
        let retried = retried.clone();
        cx.spawn(async move |_| retried.set(write.await.is_ok()))
            .detach();
    });
    wait_until(&test.runtime, cx, "a new write", |_| retried.get());
    // The system replaces the person while the app waits, and it does not stay for the failure.
    test.exit.update(cx, |exit, cx| {
        exit.request(ExitCause::Person, cx);
        exit.request(ExitCause::System, cx);
    });
    wait_until(&test.runtime, cx, "the exit", |_| QUITS.get() == 1);
}

#[gpui_kit::test]
fn a_closed_surface_does_not_hold_the_exit(cx: &mut TestAppContext) {
    let test = exit_test(cx);
    let surface = test.exit.read_with(cx, |exit, _| {
        exit.save_before(|_| PendingSave::Held("Held".into()))
    });
    drop(surface);
    test.exit
        .update(cx, |exit, cx| exit.request(ExitCause::Person, cx));
    wait_until(&test.runtime, cx, "the exit", |_| QUITS.get() == 1);
}
