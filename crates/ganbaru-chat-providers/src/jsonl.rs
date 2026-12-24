//! Line framing shared by the transports that exchange one JSON value per line.

use crate::response_map::ResponseMap;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

/// One line read by [`read_bounded_line`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BoundedLine {
    pub byte_length: usize,
    pub oversized: bool,
}

/// Reads one line into `output` and keeps at most one byte more than `max_payload_bytes` of it.
///
/// Returns `None` at the end of the stream.
pub(crate) async fn read_bounded_line<R>(
    reader: &mut R,
    output: &mut Vec<u8>,
    max_payload_bytes: usize,
) -> std::io::Result<Option<BoundedLine>>
where
    R: AsyncBufRead + Unpin,
{
    let mut byte_length = 0_usize;
    loop {
        let (consumed, found_newline) = {
            let available = reader.fill_buf().await?;
            if available.is_empty() {
                if byte_length == 0 {
                    return Ok(None);
                }
                return Ok(Some(BoundedLine {
                    byte_length,
                    oversized: byte_length > max_payload_bytes,
                }));
            }
            let newline = available.iter().position(|byte| *byte == b'\n');
            let consumed = newline.map_or(available.len(), |index| index + 1);
            let remaining = max_payload_bytes
                .saturating_add(1)
                .saturating_sub(output.len());
            output.extend_from_slice(&available[..consumed.min(remaining)]);
            (consumed, newline.is_some())
        };
        byte_length = byte_length.saturating_add(consumed);
        reader.consume(consumed);
        if found_newline {
            return Ok(Some(BoundedLine {
                byte_length,
                oversized: byte_length > max_payload_bytes.saturating_add(1),
            }));
        }
    }
}

/// Writes queued frames until shutdown, a closed queue, or a write failure.
///
/// The task sleeps until a frame or the shutdown signal arrives. Shutdown wins over a
/// queued frame, and a dropped shutdown sender counts as shutdown.
/// `closed` is the answer of every request still waiting when the task ends.
pub(crate) async fn write_messages<W, F>(
    mut writer: W,
    mut outbound: mpsc::Receiver<Vec<u8>>,
    mut shutdown: oneshot::Receiver<()>,
    pending: ResponseMap<F>,
    closed: F,
) where
    W: AsyncWrite + Send + Unpin + 'static,
    F: Clone,
{
    loop {
        let message = tokio::select! {
            biased;
            _ = &mut shutdown => break,
            message = outbound.recv() => match message {
                Some(message) => message,
                None => break,
            },
        };
        if writer.write_all(&message).await.is_err() || writer.flush().await.is_err() {
            break;
        }
    }
    let _ = writer.shutdown().await;
    pending.close(closed);
}
