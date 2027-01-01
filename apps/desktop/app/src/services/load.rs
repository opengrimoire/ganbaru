//! The state of one value that a view reads from a service.

use super::bridge::{Bridge, WorkError};
use gpui_kit::{Context, SharedString, Task};
use std::fmt::Display;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(0);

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
    /// Starts to read `target` into the field that `field` names. An earlier request of that field
    /// is dropped.
    pub fn start<V: 'static, E: Display + Send + 'static>(
        view: &mut V,
        field: fn(&mut V) -> &mut Self,
        target: K,
        bridge: &Bridge,
        work: impl Future<Output = Result<T, E>> + Send + 'static,
        cx: &mut Context<V>,
    ) {
        let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
        let read = bridge.read(cx, work);
        let task = cx.spawn(async move |view, cx| {
            let result = read.await;
            // The view is gone when this fails, and nobody waits for the value.
            let _ = view.update(cx, |view, cx| {
                if field(view).accept(token, result) {
                    cx.notify();
                }
            });
        });
        let state = field(view);
        let previous = match std::mem::replace(state, Self::Idle) {
            Self::Ready { target: old, value } if old == target => Some(value),
            Self::Loading {
                target: old,
                previous,
                ..
            } if old == target => previous,
            _ => None,
        };
        *state = Self::Loading {
            target,
            token,
            previous,
            _task: task,
        };
        cx.notify();
    }

    /// Takes the result of the request `token`, and returns whether it is the current one.
    fn accept<E: Display>(&mut self, token: u64, result: Result<T, WorkError<E>>) -> bool {
        match std::mem::replace(self, Self::Idle) {
            Self::Loading {
                target,
                token: current,
                ..
            } if current == token => {
                *self = match result {
                    Ok(value) => Self::Ready { target, value },
                    Err(error) => Self::Failed {
                        target,
                        error: error.to_string().into(),
                    },
                };
                true
            }
            other => {
                *self = other;
                false
            }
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
