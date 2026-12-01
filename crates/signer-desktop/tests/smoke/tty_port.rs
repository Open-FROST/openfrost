//! A terminal device opened as a plain file, as the app's serial port.

use frostsnap_coordinator::serialport::{
    self, ClearBuffer, DataBits, FlowControl, Parity, StopBits,
};
use nix::fcntl::OFlag;
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::OpenOptionsExt;
use std::time::Duration;

pub struct TtyPort {
    file: File,
    name: String,
}

impl TtyPort {
    pub fn open(path: &str) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlag::O_NOCTTY.bits())
            .open(path)?;
        Ok(TtyPort {
            file,
            name: path.into(),
        })
    }

    fn readable(&self) -> bool {
        let mut fds = [PollFd::new(self.file.as_fd(), PollFlags::POLLIN)];
        poll(&mut fds, PollTimeout::ZERO).unwrap_or(0) > 0
    }
}

impl Read for TtyPort {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf)
    }
}

impl Write for TtyPort {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl serialport::SerialPort for TtyPort {
    fn name(&self) -> Option<String> {
        Some(self.name.clone())
    }
    /// The app only asks whether anything is waiting.
    fn bytes_to_read(&self) -> serialport::Result<u32> {
        Ok(u32::from(self.readable()))
    }
    fn baud_rate(&self) -> serialport::Result<u32> {
        unimplemented!()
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
