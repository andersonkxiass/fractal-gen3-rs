//! Live messages and the request/response conversation, against a scripted device.

mod common;

use std::collections::VecDeque;
use std::time::Duration;

use fractal_gen3::body::MODEL_FM3;
use fractal_gen3::device::{Device, DeviceError, Transport};
use fractal_gen3::protocol::{self, FrameSplitter, Message, effect_id, frame};

const M: u8 = MODEL_FM3;

/// Reference frames from the TypeScript builders, which were used against an FM3.
#[test]
fn requests_match_the_reference_bytes() {
    let cases: [(&str, Vec<u8>, &[u8]); 10] = [
        (
            "request_preset_dump",
            protocol::request_preset_dump(M, 491),
            &[
                0xf0, 0x00, 0x01, 0x74, 0x11, 0x03, 0x03, 0x6b, 0x00, 0x7f, 0xf7,
            ],
        ),
        (
            "switch_preset",
            protocol::switch_preset(M, 491),
            &[
                0xf0, 0x00, 0x01, 0x74, 0x11, 0x01, 0x27, 0x00, 0x00, 0x00, 0x00, 0x00, 0x6b, 0x03,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x5a, 0xf7,
            ],
        ),
        (
            "store_preset",
            protocol::store_preset(M, 491),
            &[
                0xf0, 0x00, 0x01, 0x74, 0x11, 0x01, 0x26, 0x00, 0x00, 0x00, 0x00, 0x00, 0x6b, 0x03,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x5b, 0xf7,
            ],
        ),
        (
            "set_scene",
            protocol::set_scene(M, 1),
            &[0xf0, 0x00, 0x01, 0x74, 0x11, 0x0c, 0x01, 0x19, 0xf7],
        ),
        (
            "get_scene",
            protocol::get_scene(M),
            &[0xf0, 0x00, 0x01, 0x74, 0x11, 0x0c, 0x7f, 0x67, 0xf7],
        ),
        (
            "set_bypass",
            protocol::set_bypass(M, 70, true),
            &[
                0xf0, 0x00, 0x01, 0x74, 0x11, 0x0a, 0x46, 0x00, 0x01, 0x59, 0xf7,
            ],
        ),
        (
            "set_channel",
            protocol::set_channel(M, 70, 2),
            &[
                0xf0, 0x00, 0x01, 0x74, 0x11, 0x0b, 0x46, 0x00, 0x02, 0x5b, 0xf7,
            ],
        ),
        (
            "set_param_ordinal",
            protocol::set_param_ordinal(M, 70, 6, 5),
            &[
                0xf0, 0x00, 0x01, 0x74, 0x11, 0x01, 0x09, 0x00, 0x46, 0x00, 0x06, 0x00, 0x00, 0x00,
                0x00, 0x05, 0x04, 0x00, 0x00, 0x00, 0x00, 0x5d, 0xf7,
            ],
        ),
        (
            "set_param_raw",
            protocol::set_param_raw(M, 70, 8, 3072),
            &[
                0xf0, 0x00, 0x01, 0x74, 0x11, 0x01, 0x52, 0x00, 0x46, 0x00, 0x08, 0x00, 0x00, 0x03,
                0x00, 0x6a, 0x03, 0x00, 0x00, 0x00, 0x00, 0x63, 0xf7,
            ],
        ),
        (
            "read_block",
            protocol::read_block(M, 70),
            &[0xf0, 0x00, 0x01, 0x74, 0x11, 0x1f, 0x46, 0x00, 0x4d, 0xf7],
        ),
    ];
    for (name, got, want) in cases {
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn floats_and_septets_round_trip() {
    for v in [0.0f32, 1.0, 5.0, 0.046_875, 330.0] {
        assert_eq!(protocol::decode_f32(&protocol::encode_f32(v)), v);
    }
    assert_eq!(protocol::decode14(0x6b, 0x03), 491);
    assert_eq!(effect_id("Delay", 1), Some(70));
    assert_eq!(effect_id("Drive", 2), Some(119));
    assert_eq!(effect_id("Delay", 5), None);
}

#[test]
fn splitter_reassembles_frames_across_reads() {
    let a = protocol::get_scene(M);
    let b = protocol::set_scene(M, 3);
    let mut stream = vec![0x00, 0x42]; // noise before the first frame
    stream.extend(&a);
    stream.extend(&b);
    let mut s = FrameSplitter::new();
    let mut frames = Vec::new();
    for piece in stream.chunks(3) {
        frames.extend(s.push(piece));
    }
    assert_eq!(frames, [a, b]);
}

#[test]
fn bad_checksums_and_other_models_are_ignored() {
    let mut f = protocol::set_scene(M, 2);
    assert_eq!(protocol::parse(M, &f), Some(Message::Scene(2)));
    assert_eq!(protocol::parse(0x12, &f), None);
    f[6] ^= 1;
    assert_eq!(protocol::parse(M, &f), None);
}

/// A device that answers each request with scripted frames.
struct Scripted {
    /// (request prefix to match, frames to answer)
    script: VecDeque<(Vec<u8>, Vec<Vec<u8>>)>,
    pending: VecDeque<u8>,
    sent: Vec<Vec<u8>>,
}

impl Scripted {
    fn new(script: Vec<(Vec<u8>, Vec<Vec<u8>>)>) -> Self {
        Scripted {
            script: script.into(),
            pending: VecDeque::new(),
            sent: Vec::new(),
        }
    }
}

impl Transport for Scripted {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.sent.push(bytes.to_vec());
        if self
            .script
            .front()
            .is_some_and(|(req, _)| bytes.starts_with(req))
        {
            let (_, replies) = self.script.pop_front().unwrap();
            self.pending.extend(replies.into_iter().flatten());
        }
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8], _timeout: Duration) -> std::io::Result<usize> {
        // Deliver in small pieces, as a serial port would.
        let n = self.pending.len().min(buf.len()).min(64);
        for b in buf.iter_mut().take(n) {
            *b = self.pending.pop_front().unwrap();
        }
        if n == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(n)
    }
}

fn device(script: Vec<(Vec<u8>, Vec<Vec<u8>>)>) -> Device<Scripted> {
    let mut d = Device::new(Scripted::new(script), M);
    d.timeout = Duration::from_millis(200);
    d
}

fn split(bytes: &[u8]) -> Vec<Vec<u8>> {
    FrameSplitter::new().push(bytes)
}

#[test]
fn export_collects_the_dump() {
    let dump = common::dump_from_body(&vec![1u8; 0x2000]);
    let noise = frame(M, 0x75, &[0, 0, 1, 2, 3]); // an unrelated broadcast
    let mut replies = vec![noise];
    replies.extend(split(&dump.to_bytes()));
    let mut d = device(vec![(protocol::request_preset_dump(M, 491), replies)]);
    assert_eq!(d.export_preset(491).unwrap(), dump);
}

#[test]
fn scene_and_block_read() {
    let values: Vec<u8> = [5u16, 18, 300, 7]
        .iter()
        .flat_map(|&v| [(v & 0x7f) as u8, ((v >> 7) & 0x7f) as u8, (v >> 14) as u8])
        .collect();
    let mut body = vec![0, 0];
    body.extend(values);
    let mut d = device(vec![
        (protocol::set_scene(M, 2), vec![frame(M, 0x0c, &[2])]),
        (
            protocol::read_block(M, 70),
            vec![
                frame(M, 0x74, &[0x46, 0, 4, 0]),
                frame(M, 0x75, &body),
                frame(M, 0x76, &[]),
            ],
        ),
    ]);
    assert_eq!(d.set_scene(3).unwrap(), 3);
    let read = d.read_block(70).unwrap();
    assert_eq!(read.values, [5, 18, 300, 7]);
    assert_eq!(read.value(2, 1, 0), Some(300));
    assert_eq!(read.value(2, 1, 2), None);
}

fn result(func: u8, code: u8) -> Vec<u8> {
    frame(M, 0x64, &[func, code])
}

#[test]
fn refusals_and_silence_are_reported() {
    let mut d = device(vec![(
        protocol::store_preset(M, 491),
        vec![result(0x01, 0x05)],
    )]);
    assert!(matches!(
        d.store_preset(491),
        Err(DeviceError::Refused {
            func: 0x01,
            code: 0x05
        })
    ));
    assert!(matches!(d.scene(), Err(DeviceError::Timeout(_))));
    assert!(
        matches!(d.switch_preset(12), Err(DeviceError::Timeout(_))),
        "a switch must be echoed"
    );
}

#[test]
fn switch_and_store_wait_for_their_echo() {
    let echo = |sub: u8| {
        let mut p = vec![sub, 0, 0, 0, 0, 0, 0x64, 0x02];
        p.extend([0u8; 7]);
        frame(M, 0x01, &p)
    };
    let mut d = device(vec![
        (protocol::switch_preset(M, 491), vec![echo(0x27)]),
        (protocol::store_preset(M, 491), vec![echo(0x27), echo(0x26)]),
    ]);
    d.switch_preset(491).unwrap();
    d.store_preset(491).unwrap();
}

#[test]
fn dump_write_needs_every_frame_accepted() {
    let dump = common::dump_from_body(&vec![1u8; 0x2000]);
    let header = protocol::frame(M, 0x77, &dump.header_payload);
    let ok: Vec<Vec<u8>> = [0x77]
        .into_iter()
        .chain([0x78; 8])
        .chain([0x79])
        .map(|f| result(f, 0))
        .collect();
    let mut bad_chunk = ok.clone();
    bad_chunk[3] = result(0x78, 0x01);
    let mut rejected = ok.clone();
    rejected[9] = result(0x79, 0x12);

    let mut d = device(vec![(header.clone(), ok)]);
    d.send_dump(&dump).unwrap();
    let mut d = device(vec![(header.clone(), bad_chunk)]);
    assert!(matches!(
        d.send_dump(&dump),
        Err(DeviceError::Refused {
            func: 0x78,
            code: 0x01
        })
    ));
    let mut d = device(vec![(header, rejected)]);
    let err = d.send_dump(&dump).unwrap_err();
    assert!(err.to_string().contains("nothing was written"), "{err}");
}

#[test]
fn channel_and_bypass_check_the_reported_state() {
    let mut d = device(vec![
        (
            protocol::set_channel(M, 70, 2),
            vec![frame(M, 0x0b, &[0x46, 0, 2])],
        ),
        (
            protocol::set_channel(M, 70, 3),
            vec![frame(M, 0x0b, &[0x46, 0, 0])],
        ),
        (
            protocol::get_bypass(M, 70),
            vec![frame(M, 0x0a, &[0x46, 0, 1])],
        ),
    ]);
    d.set_channel(70, 2).unwrap();
    assert!(matches!(
        d.set_channel(70, 3),
        Err(DeviceError::Unexpected(_))
    ));
    assert!(d.bypassed(70).unwrap());
}

#[test]
fn param_set_returns_the_echo() {
    let mut echo = vec![0x09, 0x00, 0x46, 0x00, 0x06, 0x00];
    echo.extend(protocol::encode_f32(5.0));
    echo.extend([0u8; 30]);
    let mut d = device(vec![(
        protocol::set_param_ordinal(M, 70, 6, 5),
        vec![frame(M, 0x01, &echo)],
    )]);
    assert_eq!(d.set_param_ordinal(70, 6, 5).unwrap().value, 5.0);
}

#[test]
fn a_parameter_echo_carries_the_unit_display_text() {
    // Captured from an FM3 (firmware 12): Reverb 1 time set to raw 20000.
    let mut f = vec![0xF0, 0x00, 0x01, 0x74, M, 0x01];
    f.extend([
        0x52, 0x00, 0x42, 0x00, 0x01, 0x00, 0x38, 0x02, 0x71, 0x74, 0x03,
    ]);
    f.extend([
        0x00, 0x00, 0x20, 0x00, 0x19, 0x4C, 0x05, 0x63, 0x29, 0x64, 0x40, 0x73,
    ]);
    f.extend([0x32, 0x58, 0x60, 0x06, 0x6B, 0x4C, 0x00, 0x00, 0x00, 0x00]);
    f.push(f.iter().fold(0u8, |a, b| a ^ b) & 0x7F);
    f.push(0xF7);
    match protocol::parse(M, &f) {
        Some(Message::ParamEcho {
            effect_id,
            param_id,
            value,
            text,
            ..
        }) => {
            assert_eq!((effect_id, param_id), (66, 1));
            assert!((value - 20000.0 / 65534.0).abs() < 1e-4);
            assert_eq!(text.as_deref(), Some("30.59 sec"));
        }
        other => panic!("{other:?}"),
    }
}
