use deplao_core::{BackendCommand, BackendEvent, ConnectionStatus};
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;

/// Tay cầm bất đồng bộ gọn nhẹ để GUI đẩy `BackendCommand` sang worker `tokio`
/// với độ phức tạp O(1), không bao giờ làm khựng luồng vẽ hay bộ gõ UniKey/EVKey.
#[derive(Debug, Clone)]
pub struct BackendHandle {
    cmd_tx: mpsc::UnboundedSender<BackendCommand>,
}

impl BackendHandle {
    pub fn send(&self, cmd: BackendCommand) -> bool {
        self.cmd_tx.send(cmd).is_ok()
    }
}

/// Gói thông điệp gửi từ luồng `tokio` lên `iced::Subscription`.
#[derive(Debug, Clone)]
pub enum WorkerOutput {
    Connected(BackendHandle),
    Event(BackendEvent),
}

/// Khởi chạy Actor Backend trên `tokio` và trả về một `Stream` sự kiện cho `iced::Subscription::run`.
pub fn start_worker_stream() -> UnboundedReceiverStream<WorkerOutput> {
    let (out_tx, out_rx) = mpsc::unbounded_channel();

    tokio::spawn(async move {
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
        let handle = BackendHandle { cmd_tx };

        let _ = out_tx.send(WorkerOutput::Connected(handle));
        let _ = out_tx.send(WorkerOutput::Event(BackendEvent::StatusChanged(
            ConnectionStatus::ConnectedMock,
        )));

        let mut tick: u64 = 0;
        while let Some(cmd) = cmd_rx.recv().await {
            match cmd {
                BackendCommand::Ping => {
                    tick += 1;
                    tracing::debug!(tick, "Backend actor xử lý lệnh Ping");
                    let _ = out_tx.send(WorkerOutput::Event(BackendEvent::Pong { tick }));
                }
            }
        }
    });

    UnboundedReceiverStream::new(out_rx)
}
