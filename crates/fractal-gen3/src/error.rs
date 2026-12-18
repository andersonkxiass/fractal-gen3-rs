use std::fmt;

/// Errors from parsing or building preset data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The input ends before a complete frame.
    Truncated { offset: usize },
    /// A frame is malformed or out of place.
    Framing { offset: usize, reason: &'static str },
    /// A frame checksum does not match its bytes.
    Checksum {
        offset: usize,
        expected: u8,
        found: u8,
    },
    /// A frame has the wrong length for its function.
    FrameLength {
        offset: usize,
        expected: usize,
        found: usize,
    },
    /// A buffer has the wrong size.
    Size {
        what: &'static str,
        expected: usize,
        found: usize,
    },
    /// The compressed body cannot be decoded.
    Huffman(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated { offset } => {
                write!(f, "input ends inside a frame at offset {offset}")
            }
            Error::Framing { offset, reason } => {
                write!(f, "bad frame at offset {offset}: {reason}")
            }
            Error::Checksum {
                offset,
                expected,
                found,
            } => {
                write!(
                    f,
                    "checksum mismatch at offset {offset}: expected {expected:#04x}, found {found:#04x}"
                )
            }
            Error::FrameLength {
                offset,
                expected,
                found,
            } => {
                write!(
                    f,
                    "frame at offset {offset} is {found} bytes, expected {expected}"
                )
            }
            Error::Size {
                what,
                expected,
                found,
            } => write!(f, "{what} is {found} bytes, expected {expected}"),
            Error::Huffman(reason) => write!(f, "compressed body: {reason}"),
        }
    }
}

impl std::error::Error for Error {}
