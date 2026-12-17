//! Operation queue (FIFO, one running at a time) and its progress line

use std::collections::VecDeque;

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Gauge, Paragraph},
};
use tlacuache_tui_core::fs::ops_runner::{self, OpHandle, OpReport, OpRequest, RunnerEvent};
use tlacuache_tui_core::theme::Theme;

use crate::ui::theme::{color, fg};
use tlacuache_tui_core::ops::{ConflictInfo, ConflictResolution, OperationProgress};

use crate::ui::tab_page::count_label;

struct RunningOp {
    request: OpRequest,
    handle: OpHandle,
    progress: OperationProgress,
    cancelling: bool,
}

/// Something the app has to react to
#[derive(Debug, Clone)]
pub enum OpsEvent {
    /// The running operation waits for an answer ([`OpsPanel::resolve`])
    Conflict(ConflictInfo),
    /// An operation ended
    Finished(OpRequest, OpReport),
}

#[derive(Default)]
pub struct OpsPanel {
    queue: VecDeque<OpRequest>,
    running: Option<RunningOp>,
}

impl OpsPanel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether an operation is running or queued
    pub fn is_busy(&self) -> bool {
        self.running.is_some() || !self.queue.is_empty()
    }

    pub fn enqueue(&mut self, request: OpRequest) {
        self.queue.push_back(request);
        self.start_next();
    }

    fn start_next(&mut self) {
        if self.running.is_none()
            && let Some(request) = self.queue.pop_front()
        {
            let handle = ops_runner::spawn(request.clone());
            self.running = Some(RunningOp {
                request,
                handle,
                progress: OperationProgress::default(),
                cancelling: false,
            });
        }
    }

    /// Answer the pending conflict of the running operation
    pub fn resolve(&mut self, resolution: ConflictResolution) {
        if let Some(op) = &self.running {
            op.handle.resolve(resolution);
        }
    }

    /// Cancel the running operation and drop the queued ones
    pub fn cancel_all(&mut self) {
        self.queue.clear();
        if let Some(op) = &mut self.running {
            op.cancelling = true;
            op.handle.cancel();
        }
    }

    /// Collect progress, conflicts and completions from the running operation
    pub fn poll(&mut self) -> Vec<OpsEvent> {
        let mut events = Vec::new();
        while let Some(op) = &mut self.running {
            let mut finished = None;
            while let Ok(event) = op.handle.events.try_recv() {
                match event {
                    RunnerEvent::Progress(p) => op.progress = p,
                    RunnerEvent::Conflict(info) => events.push(OpsEvent::Conflict(info)),
                    RunnerEvent::Finished(report) => {
                        finished = Some(report);
                        break;
                    }
                }
            }
            let Some(report) = finished else { break };
            let op = self.running.take().unwrap();
            events.push(OpsEvent::Finished(op.request, report));
            self.start_next();
        }
        events
    }

    /// Draw the progress line of the running operation
    pub fn render(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let Some(op) = &self.running else { return };
        let p = &op.progress;
        let verb = if op.cancelling {
            "Cancelando"
        } else {
            match op.request {
                OpRequest::Copy { .. } => "Copiando",
                OpRequest::Move { .. } => "Moviendo",
                OpRequest::Trash { .. } => "A la papelera",
                OpRequest::Delete { .. } => "Borrando",
            }
        };
        let current = p
            .current_file
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let ratio = if p.total_bytes > 0 {
            (p.completed_bytes as f64 / p.total_bytes as f64).clamp(0.0, 1.0)
        } else if p.total_files > 0 {
            (p.completed_files as f64 / p.total_files as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let mut info = format!(
            " {} {} de {}",
            verb,
            p.completed_files.min(p.total_files),
            count_label(p.total_files)
        );
        if p.speed_bytes_per_sec > 0.0 && p.total_bytes > 0 {
            info.push_str(&format!(" · {} · {}", p.format_speed(), p.format_eta()));
        }
        if !self.queue.is_empty() {
            info.push_str(&format!(" · {} en cola", self.queue.len()));
        }
        info.push_str(" · Esc cancela ");

        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(35), Constraint::Min(0)])
            .split(area);
        let gauge = Gauge::default()
            .gauge_style(fg(theme.accent).bg(color(theme.selection.background)))
            .ratio(ratio)
            .label(format!("{:.0}% {}", ratio * 100.0, current));
        frame.render_widget(gauge, columns[0]);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                info,
                fg(theme.status_bar.foreground),
            )))
            .style(Style::default().bg(color(theme.status_bar.background))),
            columns[1],
        );
    }
}

/// One-line summary of a finished operation for the status bar
pub fn summarize(request: &OpRequest, report: &OpReport) -> String {
    let what = match request {
        OpRequest::Copy { .. } => "Copiados",
        OpRequest::Move { .. } => "Movidos",
        OpRequest::Trash { .. } => "Enviados a la papelera",
        OpRequest::Delete { .. } => "Borrados",
    };
    let mut text = format!("{}: {}", what, count_label(report.done));
    if report.skipped > 0 {
        text.push_str(&format!(" · {} omitidos", report.skipped));
    }
    if report.cancelled {
        text.push_str(" · cancelado");
    }
    match report.errors.len() {
        0 => {}
        1 => text.push_str(&format!(" · error: {}", report.errors[0])),
        n => text.push_str(&format!(
            " · {} errores, el primero: {}",
            n, report.errors[0]
        )),
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn test_queue_runs_in_order_and_reports() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("a.txt"), dir.path().join("dst"));
        std::fs::write(&src, "x").unwrap();
        std::fs::create_dir(&dst).unwrap();

        let mut panel = OpsPanel::new();
        panel.enqueue(OpRequest::Copy {
            sources: vec![src.clone()],
            dest_dir: dst.clone(),
        });
        panel.enqueue(OpRequest::Move {
            sources: vec![src.clone()],
            dest_dir: dst.join("..").join("dst"),
        });
        assert!(panel.is_busy());

        let mut finished = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while panel.is_busy() && Instant::now() < deadline {
            for event in panel.poll() {
                match event {
                    OpsEvent::Finished(req, report) => finished.push((req, report)),
                    // The move finds the copy already there: skip it
                    OpsEvent::Conflict(_) => panel.resolve(ConflictResolution {
                        action: tlacuache_tui_core::ops::ConflictAction::Skip,
                        new_name: None,
                    }),
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(finished.len(), 2);
        assert!(matches!(finished[0].0, OpRequest::Copy { .. }));
        assert_eq!(finished[0].1.done, 1);
        assert_eq!(finished[1].1.skipped, 1);
        assert_eq!(
            summarize(&finished[1].0, &finished[1].1),
            "Movidos: 0 elementos · 1 omitidos"
        );
    }
}
