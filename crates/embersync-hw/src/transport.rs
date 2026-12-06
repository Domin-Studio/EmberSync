//! Transport abstraction so protocol code can be unit-tested against scripted mock transports.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum TransportError {
    #[error("device disconnected")]
    Disconnected,
    #[error("i/o error: {0}")]
    Io(String),
    #[error("timed out waiting for the device")]
    Timeout,
}

/// Minimal HID-like transport. `data[0]` is always the report ID (0 if the device uses none),
/// matching hidapi semantics.
pub trait Transport: Send {
    fn write(&mut self, data: &[u8]) -> Result<(), TransportError>;
    /// Read an input report; returns bytes read (0 = timeout).
    fn read_timeout(&mut self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, TransportError>;
    fn send_feature(&mut self, data: &[u8]) -> Result<(), TransportError>;
    /// `buf[0]` must be set to the report ID before calling.
    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize, TransportError>;
}

/// What a mock transport saw, for assertions in protocol tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    Write(Vec<u8>),
    Feature(Vec<u8>),
}

#[derive(Default)]
struct MockInner {
    sent: Vec<Sent>,
    reads: VecDeque<Vec<u8>>,
    features: VecDeque<Vec<u8>>,
    fail_after: Option<usize>,
}

/// Scripted transport for tests. Cloneable handle: keep one clone to inspect traffic.
#[derive(Clone, Default)]
pub struct MockTransport(Arc<Mutex<MockInner>>);

impl MockTransport {
    pub fn new() -> Self {
        Self::default()
    }
    /// Queue a response for the next `read_timeout`.
    pub fn push_read(&self, data: &[u8]) {
        self.0.lock().unwrap().reads.push_back(data.to_vec());
    }
    /// Queue a response for the next `get_feature`.
    pub fn push_feature(&self, data: &[u8]) {
        self.0.lock().unwrap().features.push_back(data.to_vec());
    }
    pub fn sent(&self) -> Vec<Sent> {
        self.0.lock().unwrap().sent.clone()
    }
    pub fn clear(&self) {
        self.0.lock().unwrap().sent.clear();
    }
    /// Simulate unplugging after `n` more successful operations.
    pub fn disconnect_after(&self, n: usize) {
        self.0.lock().unwrap().fail_after = Some(n);
    }
    fn tick(inner: &mut MockInner) -> Result<(), TransportError> {
        match inner.fail_after {
            Some(0) => Err(TransportError::Disconnected),
            Some(ref mut n) => {
                *n -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl Transport for MockTransport {
    fn write(&mut self, data: &[u8]) -> Result<(), TransportError> {
        let mut i = self.0.lock().unwrap();
        Self::tick(&mut i)?;
        i.sent.push(Sent::Write(data.to_vec()));
        Ok(())
    }
    fn read_timeout(&mut self, buf: &mut [u8], _t: i32) -> Result<usize, TransportError> {
        let mut i = self.0.lock().unwrap();
        Self::tick(&mut i)?;
        match i.reads.pop_front() {
            Some(d) => {
                let n = d.len().min(buf.len());
                buf[..n].copy_from_slice(&d[..n]);
                Ok(n)
            }
            None => Ok(0),
        }
    }
    fn send_feature(&mut self, data: &[u8]) -> Result<(), TransportError> {
        let mut i = self.0.lock().unwrap();
        Self::tick(&mut i)?;
        i.sent.push(Sent::Feature(data.to_vec()));
        Ok(())
    }
    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
        let mut i = self.0.lock().unwrap();
        Self::tick(&mut i)?;
        match i.features.pop_front() {
            Some(d) => {
                let n = d.len().min(buf.len());
                buf[..n].copy_from_slice(&d[..n]);
                Ok(n)
            }
            None => Err(TransportError::Timeout),
        }
    }
}

#[cfg(feature = "hid")]
pub use hid::HidTransport;

#[cfg(feature = "hid")]
mod hid {
    use super::*;

    pub struct HidTransport {
        dev: hidapi::HidDevice,
    }

    impl HidTransport {
        pub fn new(dev: hidapi::HidDevice) -> Self {
            Self { dev }
        }
    }

    fn map(e: hidapi::HidError) -> TransportError {
        let s = e.to_string();
        // Windows reports unplugged devices as ERROR_DEVICE_NOT_CONNECTED (1167) or
        // ERROR_INVALID_HANDLE / ERROR_GEN_FAILURE; treat them as disconnects.
        if s.contains("1167") || s.contains("not connected") || s.contains("(6)") || s.contains("(31)") {
            TransportError::Disconnected
        } else {
            TransportError::Io(s)
        }
    }

    impl Transport for HidTransport {
        fn write(&mut self, data: &[u8]) -> Result<(), TransportError> {
            self.dev.write(data).map(|_| ()).map_err(map)
        }
        fn read_timeout(&mut self, buf: &mut [u8], t: i32) -> Result<usize, TransportError> {
            self.dev.read_timeout(buf, t).map_err(map)
        }
        fn send_feature(&mut self, data: &[u8]) -> Result<(), TransportError> {
            self.dev.send_feature_report(data).map_err(map)
        }
        fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
            self.dev.get_feature_report(buf).map_err(map)
        }
    }
}
