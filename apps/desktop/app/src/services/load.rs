//! The state of one value that a view reads from a service.

use super::bridge::{Bridge, WorkError};
use gpui_kit::{Context, SharedString, Task};
use std::fmt::Display;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(0);

/// A read that has not started. Its error is ready to show.
type Work<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// A value of type `T` that belongs to the target `K`, such as a page id.
///
/// A result changes the state only while its own request is the current one.
pub enum Load<K, T> {
    Idle,
    Loading {
        target: K,
        token: u64,
        /// The value of the same target that stays visible until the new one arrives.
        previous: Option<T>,
        /// The newest read of the same target, which starts when the current one ends.
        due: Option<Work<T>>,
        _task: Task<()>,
    },
    Ready {
        target: K,
        value: T,
    },
    Failed {
        target: K,
        error: SharedString,
    },
}

impl<K: PartialEq + 'static, T: Send + 'static> Load<K, T> {
    /// Starts to read `target` into the field that `field` names.
    ///
    /// A request of another target is dropped. A running request of the same target ends first and
    /// shows its value, so that a value that changes all the time still arrives.
    pub fn start<V: 'static, E: Display + Send + 'static>(
        view: &mut V,
        field: fn(&mut V) -> &mut Self,
        target: K,
        bridge: &Bridge,
        work: impl Future<Output = Result<T, E>> + Send + 'static,
        cx: &mut Context<V>,
    ) {
        let work: Work<T> = Box::pin(async move { work.await.map_err(|error| error.to_string()) });
        let previous = match std::mem::replace(field(view), Self::Idle) {
            Self::Loading {
                target: old,
                token,
                previous,
                _task,
                ..
            } if old == target => {
                *field(view) = Self::Loading {
                    target,
                    token,
                    previous,
                    due: Some(work),
                    _task,
                };
                return;
            }
            Self::Ready { target: old, value } if old == target => Some(value),
            _ => None,
        };
        Self::begin(view, field, target, previous, bridge.clone(), work, cx);
    }

    fn begin<V: 'static>(
        view: &mut V,
        field: fn(&mut V) -> &mut Self,
        target: K,
        previous: Option<T>,
        bridge: Bridge,
        work: Work<T>,
        cx: &mut Context<V>,
    ) {
        let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
        let read = bridge.read(cx, work);
        let task = cx.spawn(async move |view, cx| {
            let result = read.await;
            // The view is gone when this fails, and nobody waits for the value.
            let _ = view.update(cx, |view, cx| {
                Self::accept(view, field, token, result, bridge, cx);
            });
        });
        *field(view) = Self::Loading {
            target,
            token,
            previous,
            due: None,
            _task: task,
        };
        cx.notify();
    }

    /// Takes the result of the request `token` when it is the current one, and starts the read
    /// that is due.
    fn accept<V: 'static>(
        view: &mut V,
        field: fn(&mut V) -> &mut Self,
        token: u64,
        result: Result<T, WorkError<String>>,
        bridge: Bridge,
        cx: &mut Context<V>,
    ) {
        match std::mem::replace(field(view), Self::Idle) {
            Self::Loading {
                target,
                token: current,
                previous,
                due,
                ..
            } if current == token => {
                if let Some(work) = due {
                    let previous = result.ok().or(previous);
                    Self::begin(view, field, target, previous, bridge, work, cx);
                    return;
                }
                *field(view) = match result {
                    Ok(value) => Self::Ready { target, value },
                    Err(error) => Self::Failed {
                        target,
                        error: error.to_string().into(),
                    },
                };
                cx.notify();
            }
            other => *field(view) = other,
        }
    }

    /// The value to show now.
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Ready { value, .. } => Some(value),
            Self::Loading { previous, .. } => previous.as_ref(),
            Self::Idle | Self::Failed { .. } => None,
        }
    }

    /// The target of the current request or value.
    pub fn target(&self) -> Option<&K> {
        match self {
            Self::Loading { target, .. }
            | Self::Ready { target, .. }
            | Self::Failed { target, .. } => Some(target),
            Self::Idle => None,
        }
    }
}
