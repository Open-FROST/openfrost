//! These tests check the frames the client sends, and how the client reads a server's frames,
//! against RFC 6455 section 5.

mod peer;

use ofw_ws::{Limits, Message, WsError};
use peer::{
    assert_closed_with, failure, frame, frames, sent_frames, serving, serving_with, BINARY,
    CONTINUATION, FIN, INVALID_DATA, PING, PONG, PROTOCOL_ERROR, TEXT, TOO_BIG,
};

const MIB: usize = 1024 * 1024;

/// These limits let a test reach the message limit with small frames.
fn small() -> Limits {
    Limits {
        max_frame: 10,
        max_message: 15,
        ..Limits::default()
    }
}

#[test]
fn client_frames_are_masked() {
    let mut socket = serving(vec![]);
    socket.send_text("hello").unwrap();
    socket.send_binary(b"hello").unwrap();
    socket.send_binary(b"hello").unwrap();
    let sent = sent_frames(&socket.get_ref().written);
    let firsts: Vec<u8> = sent.iter().map(|frame| frame.first).collect();
    assert_eq!(firsts, [FIN | TEXT, FIN | BINARY, FIN | BINARY]);
    for frame in &sent {
        assert!(frame.mask.is_some(), "a client frame must be masked");
        assert_eq!(frame.payload, b"hello");
    }
    // Three random masks are all equal with a chance of 2^-64.
    let same = sent.iter().all(|frame| frame.mask == sent[0].mask);
    assert!(!same, "each frame takes a fresh mask");
}

#[test]
fn client_frames_give_the_shortest_length() {
    let mut socket = serving(vec![]);
    let lengths = [0, 125, 126, 0xffff, 0x10000];
    for len in lengths {
        socket.send_binary(&vec![7; len]).unwrap();
    }
    let sent = sent_frames(&socket.get_ref().written);
    let shorts: Vec<u8> = sent.iter().map(|frame| frame.short_length).collect();
    assert_eq!(shorts, [0, 125, 126, 126, 127]);
    for (frame, len) in sent.iter().zip(lengths) {
        assert_eq!(frame.payload, vec![7; len]);
    }
}

#[test]
fn a_server_text_frame_decodes() {
    let mut socket = serving(frame(FIN | TEXT, "héllo".as_bytes()));
    assert_eq!(socket.read().unwrap(), Message::Text("héllo".into()));
}

#[test]
fn a_server_binary_frame_decodes() {
    let mut socket = serving(frame(FIN | BINARY, &[0, 1, 0xff]));
    assert_eq!(socket.read().unwrap(), Message::Binary(vec![0, 1, 0xff]));
}

#[test]
fn a_server_frame_with_a_16_bit_length_decodes() {
    let mut socket = serving(frame(FIN | BINARY, &[9; 200]));
    assert_eq!(socket.read().unwrap(), Message::Binary(vec![9; 200]));
}

#[test]
fn a_fragmented_message_reassembles() {
    let mut socket = serving(frames(&[
        frame(TEXT, b"Hel"),
        frame(CONTINUATION, b""),
        frame(FIN | CONTINUATION, b"lo"),
        frame(FIN | BINARY, b"next"),
    ]));
    assert_eq!(socket.read().unwrap(), Message::Text("Hello".into()));
    assert_eq!(socket.read().unwrap(), Message::Binary(b"next".to_vec()));
}

#[test]
fn text_split_inside_a_character_reassembles() {
    let mut socket = serving(frames(&[
        frame(TEXT, &[b'a', 0xc3]),
        frame(FIN | CONTINUATION, &[0xa9]),
    ]));
    assert_eq!(socket.read().unwrap(), Message::Text("aé".into()));
}

#[test]
fn a_ping_is_answered_with_the_same_payload() {
    let mut socket = serving(frames(&[
        frame(FIN | PING, b"are you there"),
        frame(FIN | TEXT, b"yes"),
    ]));
    assert_eq!(socket.read().unwrap(), Message::Text("yes".into()));
    let sent = sent_frames(&socket.get_ref().written);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].first, FIN | PONG);
    assert!(sent[0].mask.is_some());
    assert_eq!(sent[0].payload, b"are you there");
}

#[test]
fn a_ping_inside_a_fragmented_message_is_answered() {
    let mut socket = serving(frames(&[
        frame(BINARY, b"ab"),
        frame(FIN | PING, b"1"),
        frame(FIN | PONG, b"unasked"),
        frame(FIN | CONTINUATION, b"cd"),
    ]));
    assert_eq!(socket.read().unwrap(), Message::Binary(b"abcd".to_vec()));
    let sent = sent_frames(&socket.get_ref().written);
    assert_eq!(sent.len(), 1);
    let pong = (sent[0].first, &sent[0].payload[..]);
    assert_eq!(pong, (FIN | PONG, &b"1"[..]));
}

#[test]
fn a_masked_server_frame_fails() {
    let mut socket = serving(vec![FIN | TEXT, 0x80 | 2, 1, 2, 3, 4, b'h' ^ 1, b'i' ^ 2]);
    assert!(matches!(failure(&mut socket), WsError::MaskedFromServer));
    assert_closed_with(&socket, PROTOCOL_ERROR);
}

#[test]
fn a_reserved_bit_fails() {
    for rsv in [0x40, 0x20, 0x10] {
        let mut socket = serving(frame(FIN | rsv | TEXT, b"hi"));
        assert!(matches!(failure(&mut socket), WsError::ReservedBits));
        assert_closed_with(&socket, PROTOCOL_ERROR);
    }
}

#[test]
fn a_reserved_opcode_fails() {
    for opcode in [3, 7, 0xb, 0xf] {
        let mut socket = serving(frame(FIN | opcode, b""));
        assert!(matches!(failure(&mut socket), WsError::ReservedOpcode));
        assert_closed_with(&socket, PROTOCOL_ERROR);
    }
}

#[test]
fn a_2_mib_frame_fails_before_its_payload_arrives() {
    // The stream ends after the header, so reading the payload would give UnexpectedEof.
    let mut header = vec![FIN | BINARY, 127];
    header.extend((2 * MIB as u64).to_be_bytes());
    let mut socket = serving(header);
    assert!(matches!(failure(&mut socket), WsError::TooLarge));
    assert_closed_with(&socket, TOO_BIG);
}

#[test]
fn the_default_limit_takes_a_1_mib_frame() {
    let mut socket = serving(frame(FIN | BINARY, &vec![1; MIB]));
    assert_eq!(socket.read().unwrap(), Message::Binary(vec![1; MIB]));
    let mut socket = serving(frame(FIN | BINARY, &vec![1; MIB + 1]));
    assert!(matches!(failure(&mut socket), WsError::TooLarge));
}

#[test]
fn a_message_at_the_limit_is_read() {
    let bytes = frames(&[frame(BINARY, &[1; 10]), frame(FIN | CONTINUATION, &[2; 5])]);
    let mut socket = serving_with(bytes, small());
    let message = [[1; 10].as_slice(), &[2; 5]].concat();
    assert_eq!(socket.read().unwrap(), Message::Binary(message));
}

#[test]
fn a_message_over_the_limit_fails_before_its_payload_arrives() {
    // The last header says 6 more bytes, one past the limit, and its payload never arrives.
    let bytes = frames(&[frame(BINARY, &[1; 10]), vec![FIN | CONTINUATION, 6]]);
    let mut socket = serving_with(bytes, small());
    assert!(matches!(failure(&mut socket), WsError::TooLarge));
    assert_closed_with(&socket, TOO_BIG);
}

#[test]
fn a_huge_length_is_not_allocated_before_its_payload_arrives() {
    let unlimited = Limits {
        max_frame: usize::MAX,
        max_message: usize::MAX,
        max_frames: usize::MAX,
    };
    let mut header = vec![FIN | BINARY, 127];
    // The largest buffer a Vec may hold, on 32-bit and 64-bit targets.
    header.extend((isize::MAX as u64).to_be_bytes());
    let mut socket = serving_with(header, unlimited);
    assert!(matches!(failure(&mut socket), WsError::UnexpectedEof));
}

#[test]
fn invalid_utf8_text_fails() {
    let split = frames(&[frame(TEXT, &[0xc3]), frame(FIN | CONTINUATION, &[0x28])]);
    for bytes in [frame(FIN | TEXT, &[0xc3, 0x28]), split] {
        let mut socket = serving(bytes);
        assert!(matches!(failure(&mut socket), WsError::InvalidUtf8));
        assert_closed_with(&socket, INVALID_DATA);
    }
}

#[test]
fn a_125_byte_ping_is_answered() {
    let mut socket = serving(frames(&[
        frame(FIN | PING, &[5; 125]),
        frame(FIN | TEXT, b""),
    ]));
    assert_eq!(socket.read().unwrap(), Message::Text(String::new()));
    let sent = sent_frames(&socket.get_ref().written);
    assert_eq!(
        (sent[0].first, &sent[0].payload),
        (FIN | PONG, &vec![5; 125])
    );
}

#[test]
fn a_126_byte_ping_fails() {
    let mut socket = serving(frame(FIN | PING, &[0; 126]));
    assert!(matches!(failure(&mut socket), WsError::ControlTooLong));
    assert_closed_with(&socket, PROTOCOL_ERROR);
}

#[test]
fn a_fragment_out_of_place_fails() {
    let cases = [
        frame(FIN | CONTINUATION, b"no message"),
        frames(&[frame(TEXT, b"a"), frame(FIN | TEXT, b"b")]),
        frame(PING, b"fragmented control"),
    ];
    for bytes in cases {
        let mut socket = serving(bytes);
        assert!(matches!(failure(&mut socket), WsError::BadFragment));
        assert_closed_with(&socket, PROTOCOL_ERROR);
    }
}

#[test]
fn a_fragment_out_of_place_fails_before_its_payload_arrives() {
    // Each last header breaks the fragment rules, and its payload never arrives.
    let cases = [
        vec![FIN | CONTINUATION, 5],
        frames(&[frame(TEXT, b"a"), vec![FIN | TEXT, 5]]),
    ];
    for bytes in cases {
        let mut socket = serving(bytes);
        assert!(matches!(failure(&mut socket), WsError::BadFragment));
    }
    // A full message leaves no room, but a new message inside the message breaks the rules first.
    let full = Limits {
        max_frame: 10,
        max_message: 1,
        ..Limits::default()
    };
    let mut socket = serving_with(frames(&[frame(TEXT, b"a"), frame(FIN | TEXT, b"b")]), full);
    assert!(matches!(failure(&mut socket), WsError::BadFragment));
}

#[test]
fn a_length_in_too_many_bytes_fails() {
    let mut sixteen = vec![FIN | BINARY, 126, 0, 5];
    sixteen.extend([0; 5]);
    let mut sixty_four = vec![FIN | BINARY, 127];
    sixty_four.extend(200u64.to_be_bytes());
    sixty_four.extend([0; 200]);
    let mut top_bit = vec![FIN | BINARY, 127];
    top_bit.extend((1u64 << 63 | 0x10000).to_be_bytes());
    for bytes in [sixteen, sixty_four, top_bit] {
        let mut socket = serving(bytes);
        assert!(matches!(failure(&mut socket), WsError::BadLength));
    }
}

#[test]
fn the_stream_ending_mid_frame_fails() {
    let cases = [
        vec![FIN | TEXT],
        vec![FIN | BINARY, 126, 0],
        vec![FIN | BINARY, 127, 0, 0],
        vec![FIN | TEXT, 5, b'h', b'i'],
        frame(TEXT, b"Hel"),
    ];
    for bytes in cases {
        let mut socket = serving(bytes);
        assert!(matches!(failure(&mut socket), WsError::UnexpectedEof));
    }
}
