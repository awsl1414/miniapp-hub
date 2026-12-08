//! 捕获任务本轮写出的日志行，用来断言「跳过而不是写错」确实留痕。
//!
//! 任务行为只靠返回值无法区分「跳过」与「跑了但没数据」：两者都返回 `Ok(())`。
//! 所以验收必须看事件名和 `reason` 字段，而不是看是否有写入。

use std::{
    io,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogCapture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .expect("日志缓冲可锁")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl LogCapture {
    pub fn text(&self) -> String {
        let bytes = self.0.lock().expect("日志缓冲可锁").clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// 以 JSON 行格式收集日志的局部订阅器：字段带引号，便于断言 `reason` 取值。
pub fn subscriber(capture: &LogCapture) -> impl tracing::Subscriber + Send + Sync {
    let writer = capture.clone();
    tracing_subscriber::fmt()
        .json()
        .with_writer(move || writer.clone())
        .finish()
}
