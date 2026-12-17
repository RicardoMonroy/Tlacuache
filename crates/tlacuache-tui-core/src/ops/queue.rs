//! Operation queue management

use crate::ops::{ConflictInfo, ConflictResolution, ConflictResolver, Operation, OperationState};
use async_channel::{Receiver, Sender, bounded};
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Operation queue with concurrency control
pub struct OperationQueue {
    pending: Arc<Mutex<VecDeque<Operation>>>,
    running: Arc<Mutex<Vec<Operation>>>,
    completed: Arc<Mutex<VecDeque<Operation>>>,
    max_concurrent: usize,
    paused: Arc<Mutex<bool>>,
    conflict_tx: Option<Sender<ConflictInfo>>,
    conflict_rx: Option<Receiver<ConflictResolution>>,
    resolver: Arc<dyn ConflictResolver>,
    progress_tx: Sender<OperationProgressUpdate>,
}

#[derive(Debug, Clone)]
pub struct OperationProgressUpdate {
    pub operation_id: uuid::Uuid,
    pub progress: crate::ops::OperationProgress,
    pub state: OperationState,
}

impl OperationQueue {
    pub fn new(max_concurrent: usize) -> (Self, Receiver<OperationProgressUpdate>) {
        let (progress_tx, progress_rx) = bounded(100);
        let queue = Self {
            pending: Arc::new(Mutex::new(VecDeque::new())),
            running: Arc::new(Mutex::new(Vec::new())),
            completed: Arc::new(Mutex::new(VecDeque::new())),
            max_concurrent,
            paused: Arc::new(Mutex::new(false)),
            conflict_tx: None,
            conflict_rx: None,
            resolver: Arc::new(crate::ops::AutoConflictResolver::new(
                crate::ops::ConflictAction::Skip,
            )),
            progress_tx,
        };
        (queue, progress_rx)
    }

    pub fn with_resolver(
        max_concurrent: usize,
        resolver: Arc<dyn ConflictResolver>,
    ) -> (Self, Receiver<OperationProgressUpdate>) {
        let (progress_tx, progress_rx) = bounded(100);
        let queue = Self {
            pending: Arc::new(Mutex::new(VecDeque::new())),
            running: Arc::new(Mutex::new(Vec::new())),
            completed: Arc::new(Mutex::new(VecDeque::new())),
            max_concurrent,
            paused: Arc::new(Mutex::new(false)),
            conflict_tx: None,
            conflict_rx: None,
            resolver,
            progress_tx,
        };
        (queue, progress_rx)
    }

    pub fn with_conflict_channel(
        max_concurrent: usize,
        conflict_tx: Sender<ConflictInfo>,
        conflict_rx: Receiver<ConflictResolution>,
    ) -> (Self, Receiver<OperationProgressUpdate>) {
        let (progress_tx, progress_rx) = bounded(100);
        let queue = Self {
            pending: Arc::new(Mutex::new(VecDeque::new())),
            running: Arc::new(Mutex::new(Vec::new())),
            completed: Arc::new(Mutex::new(VecDeque::new())),
            max_concurrent,
            paused: Arc::new(Mutex::new(false)),
            conflict_tx: Some(conflict_tx),
            conflict_rx: Some(conflict_rx),
            resolver: Arc::new(crate::ops::AutoConflictResolver::new(
                crate::ops::ConflictAction::Skip,
            )),
            progress_tx,
        };
        (queue, progress_rx)
    }

    /// Add an operation to the queue
    pub async fn enqueue(&self, operation: Operation) {
        let mut pending = self.pending.lock().await;
        pending.push_back(operation);
    }

    /// Add multiple operations
    pub async fn enqueue_many(&self, operations: Vec<Operation>) {
        let mut pending = self.pending.lock().await;
        for op in operations {
            pending.push_back(op);
        }
    }

    /// Get the next operation to run
    pub async fn next_operation(&self) -> Option<Operation> {
        let mut pending = self.pending.lock().await;
        pending.pop_front()
    }

    /// Get the number of pending operations
    pub async fn pending_count(&self) -> usize {
        let pending = self.pending.lock().await;
        pending.len()
    }

    /// Get the number of running operations
    pub async fn running_count(&self) -> usize {
        let running = self.running.lock().await;
        running.len()
    }

    /// Check if we can start more operations
    pub async fn can_start_more(&self) -> bool {
        let running = self.running.lock().await;
        running.len() < self.max_concurrent
    }

    /// Mark an operation as running
    pub async fn start_operation(&self, mut operation: Operation) {
        operation.state = OperationState::Running;
        operation.started_at = Some(time::OffsetDateTime::now_utc());
        let mut running = self.running.lock().await;
        running.push(operation);
    }

    /// Update operation progress
    pub async fn update_progress(
        &self,
        operation_id: uuid::Uuid,
        progress: crate::ops::OperationProgress,
        state: OperationState,
    ) {
        let update = OperationProgressUpdate {
            operation_id,
            progress: progress.clone(),
            state,
        };
        let _ = self.progress_tx.send(update).await;

        // Update the operation in running list
        let mut running = self.running.lock().await;
        if let Some(op) = running.iter_mut().find(|o| o.id == operation_id) {
            op.progress = progress;
            op.state = state;
        }
    }

    /// Complete an operation (success or failure)
    pub async fn complete_operation(&self, operation_id: uuid::Uuid, error: Option<String>) {
        let mut running = self.running.lock().await;
        if let Some(idx) = running.iter().position(|o| o.id == operation_id) {
            let mut op = running.remove(idx);
            op.state = if error.is_some() {
                OperationState::Failed
            } else {
                OperationState::Completed
            };
            op.error = error;
            op.completed_at = Some(time::OffsetDateTime::now_utc());

            let mut completed = self.completed.lock().await;
            completed.push_back(op);
            if completed.len() > 1000 {
                completed.pop_front();
            }
        }
    }

    /// Pause the queue
    pub async fn pause(&self) {
        let mut paused = self.paused.lock().await;
        *paused = true;
    }

    /// Resume the queue
    pub async fn resume(&self) {
        let mut paused = self.paused.lock().await;
        *paused = false;
    }

    /// Check if queue is paused
    pub async fn is_paused(&self) -> bool {
        *self.paused.lock().await
    }

    /// Cancel a pending operation
    pub async fn cancel_pending(&self, operation_id: uuid::Uuid) -> bool {
        let mut pending = self.pending.lock().await;
        if let Some(idx) = pending.iter().position(|o| o.id == operation_id) {
            let mut op = pending.remove(idx).unwrap();
            op.state = OperationState::Cancelled;
            op.completed_at = Some(time::OffsetDateTime::now_utc());

            let mut completed = self.completed.lock().await;
            completed.push_back(op);
            true
        } else {
            false
        }
    }

    /// Cancel a running operation (marks it for cancellation)
    pub async fn cancel_running(&self, operation_id: uuid::Uuid) -> bool {
        let mut running = self.running.lock().await;
        if let Some(op) = running.iter_mut().find(|o| o.id == operation_id) {
            if op.can_cancel() {
                op.state = OperationState::Cancelled;
                true
            } else {
                false
            }
        } else {
            false
        }
    }

    /// Get all pending operations
    pub async fn get_pending(&self) -> Vec<Operation> {
        let pending = self.pending.lock().await;
        pending.iter().cloned().collect()
    }

    /// Get all running operations
    pub async fn get_running(&self) -> Vec<Operation> {
        let running = self.running.lock().await;
        running.iter().cloned().collect()
    }

    /// Get completed operations (limited)
    pub async fn get_completed(&self, limit: usize) -> Vec<Operation> {
        let completed = self.completed.lock().await;
        completed.iter().rev().take(limit).cloned().collect()
    }

    /// Clear completed operations
    pub async fn clear_completed(&self) {
        let mut completed = self.completed.lock().await;
        completed.clear();
    }

    /// Get the progress sender for external updates
    pub fn progress_sender(&self) -> Sender<OperationProgressUpdate> {
        self.progress_tx.clone()
    }

    /// Handle a conflict (called by ops_runner)
    pub async fn handle_conflict(&self, conflict: ConflictInfo) -> ConflictResolution {
        // Try to use the conflict channel first
        if let Some(tx) = &self.conflict_tx {
            let _ = tx.send(conflict.clone()).await;
            if let Some(rx) = &self.conflict_rx
                && let Ok(resolution) = rx.recv().await
            {
                return resolution;
            }
        }

        // Fall back to resolver
        self.resolver.resolve(&conflict)
    }
}

impl Default for OperationQueue {
    fn default() -> Self {
        let (queue, _rx) = Self::new(1);
        queue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    #[tokio::test]
    async fn test_queue_basic() {
        let (queue, _rx) = OperationQueue::new(2);
        assert_eq!(queue.pending_count().await, 0);
        assert_eq!(queue.running_count().await, 0);
    }

    #[tokio::test]
    async fn test_enqueue() {
        let (queue, _rx) = OperationQueue::new(2);
        let op = Operation::copy(
            vec![PathBuf::from("/tmp/a.txt")],
            PathBuf::from("/tmp/dest"),
        );
        queue.enqueue(op).await;
        assert_eq!(queue.pending_count().await, 1);
    }

    #[tokio::test]
    async fn test_concurrency_limit() {
        let (queue, _rx) = OperationQueue::new(2);
        assert!(queue.can_start_more().await);

        let op1 = Operation::copy(
            vec![PathBuf::from("/tmp/a.txt")],
            PathBuf::from("/tmp/dest1"),
        );
        let op2 = Operation::copy(
            vec![PathBuf::from("/tmp/b.txt")],
            PathBuf::from("/tmp/dest2"),
        );
        queue.start_operation(op1).await;
        queue.start_operation(op2).await;

        assert!(!queue.can_start_more().await);
    }

    #[tokio::test]
    async fn test_pause_resume() {
        let (queue, _rx) = OperationQueue::new(2);
        assert!(!queue.is_paused().await);
        queue.pause().await;
        assert!(queue.is_paused().await);
        queue.resume().await;
        assert!(!queue.is_paused().await);
    }
}
