//! Bounded JSONL transport for Pi's RPC mode.

use crate::DriverOperationContext;
use crate::jsonl::{read_bounded_line, write_messages};
use crate::live_session::{ConnectionKill, ProcessSlot, WriterShutdown};
use crate::models::{ChatError, ChatErrorCode, ChatResult};
use crate::process::ProviderProcessHandle;
use crate::response_map::{ResponseMap, ResponseSlotRefusal};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

/// Pi repeats the images of a turn, in base64, in the events that close it.
const MAX_JSONL_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_REMOTE_ERROR_CHARACTERS: usize = 2_048;
const MAX_INBOUND_MESSAGES: usize = 256;
const MAX_OUTBOUND_MESSAGES: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PiTransportFailure {
    Cancelled,
    Closed,
    Malformed(String),
    Remote(String),
    Timeout,
}

impl PiTransportFailure {
    pub fn to_chat_error(&self, operation: &str) -> ChatError {
        let (code, message, recoverable) = match self {
            Self::Cancelled => (
                ChatErrorCode::Cancelled,
                format!("Pi {operation} was cancelled"),
                true,
            ),
            Self::Timeout => (
                ChatErrorCode::Timeout,
                format!("Pi {operation} timed out"),
                true,
            ),
            Self::Closed => (
                ChatErrorCode::TransportUnavailable,
                format!("Pi became unavailable during {operation}"),
                true,
            ),
            Self::Malformed(reason) => (
                ChatErrorCode::Protocol,
                format!("Pi returned an invalid {operation} response: {reason}"),
                false,
            ),
            Self::Remote(message) => (
                ChatErrorCode::Protocol,
                format!("Pi rejected {operation}: {message}"),
                true,
            ),
        };
        ChatError::new(code, message, recoverable)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PiInboundMessage {
    Message(Value),
    Malformed { reason: String, byte_length: usize },
    Closed,
}

type PendingResponses = ResponseMap<PiTransportFailure>;
type PendingResponse = oneshot::Receiver<Result<Value, PiTransportFailure>>;

#[derive(Clone)]
pub struct PiRpcClient {
    outbound: mpsc::Sender<Vec<u8>>,
    pending: PendingResponses,
    next_request_id: Arc<AtomicU64>,
}

impl PiRpcClient {
    /// Sends `command` and waits for its answer within the limits of `context`.
    pub async fn request(
        &self,
        command: &str,
        fields: Value,
        context: &DriverOperationContext,
    ) -> Result<Value, PiTransportFailure> {
        let (request_id, receiver) = self.begin(command, fields).await?;
        await_response(receiver, &request_id, &self.pending, context).await
    }

    async fn begin(
        &self,
        command: &str,
        fields: Value,
    ) -> Result<(String, PendingResponse), PiTransportFailure> {
        let Value::Object(mut message) = fields else {
            return Err(PiTransportFailure::Malformed(
                "command shape is invalid".to_string(),
            ));
        };
        let request_id = format!(
            "ganbaru-{}",
            self.next_request_id.fetch_add(1, Ordering::Relaxed)
        );
        let receiver =
            self.pending
                .register(request_id.clone())
                .map_err(|refusal| match refusal {
                    ResponseSlotRefusal::Full => {
                        PiTransportFailure::Malformed("too many pending commands".to_string())
                    }
                    ResponseSlotRefusal::Closed(failure) => failure,
                })?;
        message.insert("id".to_string(), Value::String(request_id.clone()));
        message.insert("type".to_string(), Value::String(command.to_string()));
        if let Err(error) = self.send(Value::Object(message)).await {
            self.pending.take(&request_id);
            return Err(error);
        }
        Ok((request_id, receiver))
    }

    pub async fn send(&self, value: Value) -> Result<(), PiTransportFailure> {
        let mut bytes = serde_json::to_vec(&value).map_err(|_| {
            PiTransportFailure::Malformed("message serialization failed".to_string())
        })?;
        if bytes.len() > MAX_JSONL_MESSAGE_BYTES {
            return Err(PiTransportFailure::Malformed(
                "outbound message exceeds the byte limit".to_string(),
            ));
        }
        bytes.push(b'\n');
        self.outbound
            .send(bytes)
            .await
            .map_err(|_| PiTransportFailure::Closed)
    }
}

pub struct PiRpcConnection {
    client: PiRpcClient,
    inbound: Option<mpsc::Receiver<PiInboundMessage>>,
    reader_task: JoinHandle<()>,
    writer_task: JoinHandle<()>,
    writer_shutdown: WriterShutdown,
    process: ProcessSlot,
}

impl PiRpcConnection {
    /// Process ID of the provider process, while the connection still owns it.
    pub fn process_id(&self) -> Option<u32> {
        self.process
            .with(ProviderProcessHandle::process_id)
            .flatten()
    }

    /// Watch that tells whether the resource scope's memory ceiling stopped the provider; `None`
    /// when the provider is not scoped or was already stopped.
    pub fn memory_limit_watch(&self) -> Option<crate::process::systemd_scope::MemoryLimitWatch> {
        self.process
            .with(ProviderProcessHandle::memory_limit_watch)
            .flatten()
    }

    pub fn from_process(mut process: ProviderProcessHandle) -> ChatResult<Self> {
        let stdout = process.take_stdout()?;
        let stdin = process.take_stdin()?;
        Ok(Self::from_io(stdout, stdin, Some(process)))
    }

    #[cfg(test)]
    pub fn from_test_io<R, W>(reader: R, writer: W) -> Self
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        Self::from_io(reader, writer, None)
    }

    fn from_io<R, W>(reader: R, writer: W, process: Option<ProviderProcessHandle>) -> Self
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        let (outbound, outbound_receiver) = mpsc::channel(MAX_OUTBOUND_MESSAGES);
        let (inbound_sender, inbound) = mpsc::channel(MAX_INBOUND_MESSAGES);
        let pending = PendingResponses::new();
        let reader_task = tokio::spawn(read_messages(reader, inbound_sender, pending.clone()));
        let (writer_shutdown, shutdown_receiver) = oneshot::channel();
        let writer_task = tokio::spawn(write_messages(
            writer,
            outbound_receiver,
            shutdown_receiver,
            pending.clone(),
            PiTransportFailure::Closed,
        ));
        Self {
            client: PiRpcClient {
                outbound,
                pending,
                next_request_id: Arc::new(AtomicU64::new(1)),
            },
            inbound: Some(inbound),
            reader_task,
            writer_task,
            writer_shutdown: WriterShutdown::new(writer_shutdown),
            process: ProcessSlot::new(process),
        }
    }

    pub fn client(&self) -> PiRpcClient {
        self.client.clone()
    }

    pub fn kill_handle(&self) -> ConnectionKill {
        ConnectionKill::new(self.writer_shutdown.clone(), self.process.clone())
    }

    pub fn take_inbound(&mut self) -> ChatResult<mpsc::Receiver<PiInboundMessage>> {
        self.inbound.take().ok_or_else(|| {
            ChatError::new(
                ChatErrorCode::Conflict,
                "Pi inbound stream was already claimed",
                false,
            )
        })
    }

    pub fn diagnostic(&self) -> ChatResult<Option<String>> {
        self.process
            .with(|process| process.diagnostic().map(|value| value.text))
            .transpose()
    }

    pub async fn stop(
        &mut self,
        graceful_deadline: Duration,
        force_deadline: Duration,
    ) -> ChatResult<()> {
        self.writer_shutdown.signal();
        let _ = tokio::time::timeout(graceful_deadline, &mut self.writer_task).await;
        let process_result = self.process.stop(graceful_deadline, force_deadline).await;
        let _ = tokio::time::timeout(force_deadline, &mut self.reader_task).await;
        if !self.writer_task.is_finished() {
            self.writer_task.abort();
        }
        if !self.reader_task.is_finished() {
            self.reader_task.abort();
        }
        self.client.pending.close(PiTransportFailure::Closed);
        process_result
    }
}

impl Drop for PiRpcConnection {
    fn drop(&mut self) {
        self.writer_shutdown.signal();
        self.reader_task.abort();
        self.writer_task.abort();
        self.client.pending.close(PiTransportFailure::Closed);
    }
}

async fn await_response(
    mut receiver: PendingResponse,
    request_id: &str,
    pending: &PendingResponses,
    context: &DriverOperationContext,
) -> Result<Value, PiTransportFailure> {
    if context.is_cancelled() {
        pending.take(request_id);
        return Err(if Instant::now() >= context.deadline {
            PiTransportFailure::Timeout
        } else {
            PiTransportFailure::Cancelled
        });
    }
    let deadline = tokio::time::Instant::from_std(context.deadline);
    tokio::select! {
        biased;
        response = &mut receiver => match response {
            Ok(result) => result,
            Err(_) => Err(PiTransportFailure::Closed),
        },
        () = context.cancellation.cancelled() => {
            pending.take(request_id);
            Err(PiTransportFailure::Cancelled)
        }
        () = tokio::time::sleep_until(deadline) => {
            pending.take(request_id);
            Err(PiTransportFailure::Timeout)
        }
    }
}

async fn read_messages<R>(
    reader: R,
    inbound: mpsc::Sender<PiInboundMessage>,
    pending: PendingResponses,
) where
    R: AsyncRead + Send + Unpin + 'static,
{
    let mut reader = BufReader::new(reader);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let line = match read_bounded_line(&mut reader, &mut buffer, MAX_JSONL_MESSAGE_BYTES).await
        {
            Ok(line) => line,
            Err(_) => break,
        };
        let Some(line) = line else {
            break;
        };
        if line.oversized {
            let _ = inbound
                .send(PiInboundMessage::Malformed {
                    reason: "message exceeds the byte limit".to_string(),
                    byte_length: line.byte_length,
                })
                .await;
            continue;
        }
        let value: Value = match serde_json::from_slice(&buffer) {
            Ok(value) => value,
            Err(_) => {
                let _ = inbound
                    .send(PiInboundMessage::Malformed {
                        reason: "message is not valid JSON".to_string(),
                        byte_length: buffer.len(),
                    })
                    .await;
                continue;
            }
        };
        if route_response(&value, &pending) {
            continue;
        }
        if inbound
            .send(PiInboundMessage::Message(value))
            .await
            .is_err()
        {
            break;
        }
    }
    pending.close(PiTransportFailure::Closed);
    let _ = inbound.send(PiInboundMessage::Closed).await;
}

/// Delivers the answer to a pending command. Every other answer is left to the router: one to a
/// command that starts a turn, and one without an ID, which names a line that Pi could not read.
fn route_response(value: &Value, pending: &PendingResponses) -> bool {
    if value.get("type").and_then(Value::as_str) != Some("response") {
        return false;
    }
    let Some(request_id) = value.get("id").and_then(Value::as_str) else {
        return false;
    };
    let Some(sender) = pending.take(request_id) else {
        return false;
    };
    let result = match value.get("success").and_then(Value::as_bool) {
        Some(true) => Ok(value.get("data").cloned().unwrap_or_else(|| json!({}))),
        Some(false) => Err(PiTransportFailure::Remote(
            value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("no reason given")
                .chars()
                .take(MAX_REMOTE_ERROR_CHARACTERS)
                .collect(),
        )),
        None => Err(PiTransportFailure::Malformed(
            "response outcome is missing".to_string(),
        )),
    };
    let _ = sender.send(result);
    true
}
