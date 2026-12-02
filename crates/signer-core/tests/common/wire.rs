//! An in-memory serial line between the signer and the app. The app end is either driven by hand,
//! frame by frame, or opened as a port by the real `UsbSerialManager`.

use frostsnap_coordinator::frostsnap_comms::{
    CoordinatorSendBody, CoordinatorSendMessage, Downstream, MagicBytes, ReceiveSerial, Upstream,
    BINCODE_CONFIG,
};
use frostsnap_coordinator::frostsnap_core::bincode;
use frostsnap_coordinator::frostsnap_core::DeviceId;
use frostsnap_coordinator::serialport::{
    self, ClearBuffer, DataBits, FlowControl, Parity, StopBits,
};
use frostsnap_coordinator::{PortDesc, PortOpenError, Serial, SerialPort};
use signer_core::transport::Transport;
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub const PORT: &str = "/dev/signer";

#[derive(Default)]
struct Lines {
    to_signer: VecDeque<u8>,
    to_app: VecDeque<u8>,
}

#[derive(Clone, Default)]
pub struct Wire(Arc<(Mutex<Lines>, Condvar)>);

impl Wire {
    pub fn signer_end(&self) -> SignerEnd {
        SignerEnd(self.clone())
    }

    /// Puts `bytes` on the line as if they came from the app.
    pub fn app_writes(&self, bytes: &[u8]) {
        let (lines, ready) = &*self.0;
        lines.lock().unwrap().to_signer.extend(bytes);
        ready.notify_all();
    }

    pub fn app_sends_frame(&self, frame: ReceiveSerial<Upstream>) {
        self.app_writes(&bincode::encode_to_vec(frame, BINCODE_CONFIG).unwrap());
    }

    pub fn app_sends_magic_bytes(&self) {
        self.app_sends_frame(ReceiveSerial::MagicBytes(MagicBytes::default()));
    }

    pub fn app_sends(&self, to: DeviceId, body: CoordinatorSendBody) {
        self.app_sends_frame(ReceiveSerial::Message(
            CoordinatorSendMessage::to(to, body).into(),
        ));
    }

    /// Throws away whatever the signer wrote that the app hasn't read: the app opening the
    /// port again.
    pub fn app_drops_unread(&self) {
        self.0 .0.lock().unwrap().to_app.clear();
    }

    /// How many bytes the signer has written that the app hasn't read.
    pub fn app_unread(&self) -> usize {
        self.0 .0.lock().unwrap().to_app.len()
    }

    /// Every whole frame the signer has written that the app hasn't read yet.
    pub fn app_reads(&self) -> Vec<ReceiveSerial<Downstream>> {
        let mut lines = self.0 .0.lock().unwrap();
        let mut frames = vec![];
        loop {
            let bytes = lines.to_app.make_contiguous();
            match bincode::decode_from_slice(bytes, BINCODE_CONFIG) {
                Ok((frame, len)) => {
                    lines.to_app.drain(..len);
                    frames.push(frame);
                }
                Err(bincode::error::DecodeError::UnexpectedEnd { .. }) => return frames,
                Err(e) => panic!("the signer wrote something undecodable: {e}"),
            }
        }
    }
}

pub struct SignerEnd(Wire);

impl Transport for SignerEnd {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let (lines, ready) = &*self.0 .0;
        let lines = lines.lock().unwrap();
        let (mut lines, _) = ready
            .wait_timeout_while(lines, timeout, |lines| lines.to_signer.is_empty())
            .unwrap();
        let n = buf.len().min(lines.to_signer.len());
        for (slot, byte) in buf.iter_mut().zip(lines.to_signer.drain(..n)) {
            *slot = byte;
        }
        Ok(n)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0 .0 .0.lock().unwrap().to_app.extend(bytes);
        Ok(())
    }
}

/// The host's serial ports as `UsbSerialManager` sees them: the signer's port, while the signer is
/// connected.
#[derive(Clone)]
pub struct FakeSerial {
    wire: Wire,
    plugged: Arc<AtomicBool>,
}

impl FakeSerial {
    pub fn new(wire: &Wire) -> Self {
        FakeSerial {
            wire: wire.clone(),
            plugged: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn set_plugged(&self, plugged: bool) {
        self.plugged.store(plugged, Ordering::SeqCst);
    }
}

impl Serial for FakeSerial {
    fn available_ports(&self) -> Vec<PortDesc> {
        if !self.plugged.load(Ordering::SeqCst) {
            return vec![];
        }
        vec![PortDesc {
            id: PORT.into(),
            vid: 0x1209,
            pid: 0x0001,
            product: Some("FROST Signer".into()),
        }]
    }

    fn open_device_port(&self, _: &str, _: u32) -> Result<SerialPort, PortOpenError> {
        Ok(Box::new(AppPort(self.wire.clone())))
    }
}

struct AppPort(Wire);

impl io::Read for AppPort {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0 .0 .0.lock().unwrap().to_app.read(buf)
    }
}

impl io::Write for AppPort {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.app_writes(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl serialport::SerialPort for AppPort {
    fn name(&self) -> Option<String> {
        Some(PORT.into())
    }
    fn baud_rate(&self) -> serialport::Result<u32> {
        Ok(frostsnap_coordinator::frostsnap_comms::BAUDRATE)
    }
    fn bytes_to_read(&self) -> serialport::Result<u32> {
        Ok(self.0 .0 .0.lock().unwrap().to_app.len() as u32)
    }
    fn data_bits(&self) -> serialport::Result<DataBits> {
        unimplemented!()
    }
    fn flow_control(&self) -> serialport::Result<FlowControl> {
        unimplemented!()
    }
    fn parity(&self) -> serialport::Result<Parity> {
        unimplemented!()
    }
    fn stop_bits(&self) -> serialport::Result<StopBits> {
        unimplemented!()
    }
    fn timeout(&self) -> Duration {
        unimplemented!()
    }
    fn set_baud_rate(&mut self, _: u32) -> serialport::Result<()> {
        unimplemented!()
    }
    fn set_data_bits(&mut self, _: DataBits) -> serialport::Result<()> {
        unimplemented!()
    }
    fn set_flow_control(&mut self, _: FlowControl) -> serialport::Result<()> {
        unimplemented!()
    }
    fn set_parity(&mut self, _: Parity) -> serialport::Result<()> {
        unimplemented!()
    }
    fn set_stop_bits(&mut self, _: StopBits) -> serialport::Result<()> {
        unimplemented!()
    }
    fn set_timeout(&mut self, _: Duration) -> serialport::Result<()> {
        unimplemented!()
    }
    fn write_request_to_send(&mut self, _: bool) -> serialport::Result<()> {
        unimplemented!()
    }
    fn write_data_terminal_ready(&mut self, _: bool) -> serialport::Result<()> {
        unimplemented!()
    }
    fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
        unimplemented!()
    }
    fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
        unimplemented!()
    }
    fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
        unimplemented!()
    }
    fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
        unimplemented!()
    }
    fn bytes_to_write(&self) -> serialport::Result<u32> {
        unimplemented!()
    }
    fn clear(&self, _: ClearBuffer) -> serialport::Result<()> {
        unimplemented!()
    }
    fn try_clone(&self) -> serialport::Result<Box<dyn serialport::SerialPort>> {
        unimplemented!()
    }
    fn set_break(&self) -> serialport::Result<()> {
        unimplemented!()
    }
    fn clear_break(&self) -> serialport::Result<()> {
        unimplemented!()
    }
}
