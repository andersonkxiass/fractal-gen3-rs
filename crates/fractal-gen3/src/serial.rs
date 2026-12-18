//! A [`Transport`] over a USB serial port, for desktop systems (feature `serial`).

use std::io::{Read, Write};
use std::time::Duration;

use crate::device::Transport;

/// A unit's serial port. The port is exclusive: other editors must close it first.
pub struct SerialTransport {
    port: Box<dyn serialport::SerialPort>,
    trace: bool,
}

/// Serial ports that look like a USB unit (`usbmodem` on macOS, `ttyACM` on Linux, `COM` on Windows).
pub fn unit_ports() -> std::io::Result<Vec<String>> {
    let ports = serialport::available_ports().map_err(std::io::Error::other)?;
    Ok(ports
        .into_iter()
        .filter(|p| {
            is_unit_name(&p.port_name)
                || (cfg!(windows) && matches!(p.port_type, serialport::SerialPortType::UsbPort(_)))
        })
        .map(|p| p.port_name)
        .collect())
}

fn is_unit_name(name: &str) -> bool {
    name.contains("usbmodem") || name.contains("ttyACM")
}

impl SerialTransport {
    pub fn open(path: &str) -> std::io::Result<Self> {
        let port = serialport::new(path, 115_200)
            .timeout(Duration::from_millis(50))
            .open()
            .map_err(std::io::Error::other)?;
        Ok(SerialTransport { port, trace: false })
    }

    /// Prints the traffic to stderr.
    pub fn with_trace(mut self, trace: bool) -> Self {
        self.trace = trace;
        self
    }
}

fn trace(dir: &str, bytes: &[u8]) {
    let hex: Vec<String> = bytes.iter().take(24).map(|b| format!("{b:02x}")).collect();
    let more = if bytes.len() > 24 {
        format!(" ... ({} bytes)", bytes.len())
    } else {
        String::new()
    };
    eprintln!("{dir} {}{more}", hex.join(" "));
}

impl Transport for SerialTransport {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self.trace {
            trace(">>", bytes);
        }
        self.port.write_all(bytes)?;
        self.port.flush()
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
        self.port
            .set_timeout(timeout.max(Duration::from_millis(1)))
            .map_err(std::io::Error::other)?;
        match self.port.read(buf) {
            Ok(n) => {
                if self.trace && n > 0 {
                    trace("<<", &buf[..n]);
                }
                Ok(n)
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(0),
            Err(e) => Err(e),
        }
    }
}
