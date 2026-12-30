use crate::SHELL_BUFFER_LIMIT_BYTES;
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
};
use tokio::sync::Notify;

const DELIVERY_BYTES: usize = 64 * 1024;

/// One active shell produces bytes, and only ConnectionHandle consumes them.
/// Keep a byte queue so even a stream of one-byte packets has bounded overhead.
#[derive(Default)]
pub(crate) struct ShellBuffer {
    bytes: Mutex<VecDeque<u8>>,
    drained: Notify,
}

impl ShellBuffer {
    fn lock(&self) -> MutexGuard<'_, VecDeque<u8>> {
        self.bytes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub async fn wait_for_space(&self) {
        // There is only one waiter. notify_one retains a permit if the caller
        // drains between checking the predicate and registering the waiter.
        while self.len() == SHELL_BUFFER_LIMIT_BYTES {
            self.drained.notified().await;
        }
    }

    pub async fn push(&self, mut data: &[u8]) {
        // russh can coalesce several packets into one channel message.
        while !data.is_empty() {
            self.wait_for_space().await;
            let mut queue = self.lock();
            let n = data.len().min(SHELL_BUFFER_LIMIT_BYTES - queue.len());
            queue.extend(&data[..n]);
            data = &data[n..];
        }
    }

    pub async fn wait_empty(&self) {
        while self.len() != 0 {
            self.drained.notified().await;
        }
    }

    pub fn pop(&self) -> Option<Vec<u8>> {
        let mut queue = self.lock();
        let n = queue.len().min(DELIVERY_BYTES);
        if n == 0 {
            return None;
        }
        let bytes = queue.drain(..n).collect();
        drop(queue);
        self.drained.notify_one();
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Arc, time::Duration};
    use tokio::time::timeout;

    #[tokio::test]
    async fn coalesced_message_crossing_limit_resumes_without_a_gap() {
        let output = Arc::new(ShellBuffer::default());
        let writer = output.clone();
        let size = SHELL_BUFFER_LIMIT_BYTES + DELIVERY_BYTES + 7;
        let task = tokio::spawn(async move {
            let bytes: Vec<u8> = (0..=250).cycle().take(size).collect();
            writer.push(&bytes).await;
            writer.wait_empty().await;
        });
        timeout(Duration::from_secs(5), async {
            while output.len() != SHELL_BUFFER_LIMIT_BYTES {
                tokio::task::yield_now().await;
            }
            assert!(!task.is_finished());
            let mut offset = 0;
            while offset < size {
                if let Some(bytes) = output.pop() {
                    assert!((1..=DELIVERY_BYTES).contains(&bytes.len()));
                    for byte in bytes {
                        assert_eq!(byte, (offset % 251) as u8);
                        offset += 1;
                    }
                    assert!(output.len() <= SHELL_BUFFER_LIMIT_BYTES);
                } else {
                    tokio::task::yield_now().await;
                }
            }
            task.await.unwrap();
            assert_eq!(offset, size);
            assert_eq!(output.len(), 0);
        })
        .await
        .expect("producer did not resume");
    }
}
