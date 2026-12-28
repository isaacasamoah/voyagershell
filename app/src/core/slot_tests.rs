use super::{
    Error, Lease, Viewer, WeakViewer,
    connection::{Stream, Streams, TOTAL_LIMIT, VIEW_LIMIT},
    reader::Reader,
};
use crate::core_state::RefusalKind;
use crate::wire::Frame;
use serde_json::json;
use std::sync::{
    Arc, Mutex, OnceLock,
    mpsc::{self, Receiver, SyncSender},
};

fn streams(entries: &[(u32, &[u8], bool)]) -> Arc<Mutex<Streams>> {
    let mut streams = Streams::default();
    for &(channel, bytes, closed) in entries {
        let mut stream = Stream::default();
        stream.bytes.extend(bytes);
        stream.closed = closed;
        streams.total += bytes.len();
        streams.buffers.insert(channel, stream);
    }
    Arc::new(Mutex::new(streams))
}

fn viewer(channel: u32, streams: &Arc<Mutex<Streams>>, control: &SyncSender<Frame>) -> Viewer {
    let (input, _) = mpsc::sync_channel(1);
    Viewer {
        lease: Arc::new(Lease {
            channel,
            streams: streams.clone(),
            control: control.clone(),
            link: Arc::default(),
        }),
        initial_size: (80, 24),
        input,
        input_open: Arc::new(Mutex::new(true)),
    }
}

fn reader(streams: &Arc<Mutex<Streams>>, control: &SyncSender<Frame>, attach: u64) -> Reader {
    Reader {
        streams: streams.clone(),
        replies: Default::default(),
        attaches: Arc::new(Mutex::new([attach].into())),
        activity: Default::default(),
        control: control.clone(),
    }
}

fn closes(control: &Receiver<Frame>) -> Vec<u32> {
    control
        .try_iter()
        .filter(|frame| frame.kind == 2)
        .map(|frame| frame.channel)
        .collect()
}

#[test]
fn a_terminal_that_ended_before_install_frees_its_slot_and_channel() {
    let streams = streams(&[(7, b"crashed on startup", true)]);
    let (control, sent) = mpsc::sync_channel(4);
    let attached = viewer(7, &streams, &control);
    assert!(attached.ensure_open().is_err());
    drop(attached);
    let left = streams.lock().unwrap();
    assert_eq!((left.occupied(), left.total), (0, 0));
    assert_eq!(closes(&sent), [7]);
}

#[test]
fn a_new_viewer_refused_because_the_old_close_failed_frees_its_slot() {
    let streams = streams(&[(5, b"", false), (6, b"prompt", false)]);
    let (control, sent) = mpsc::sync_channel(1);
    control
        .try_send(Frame {
            channel: 5,
            kind: 1,
            payload: vec![0; 4],
        })
        .unwrap();
    let old = viewer(5, &streams, &control);
    let new = viewer(6, &streams, &control);
    assert!(old.close().is_err());
    drop(new);
    let left = streams.lock().unwrap();
    assert!(left.buffers.contains_key(&5));
    assert!(!left.buffers.contains_key(&6));
    assert_eq!((left.occupied(), left.total), (1, 0));
    drop(left);
    assert!(closes(&sent).is_empty());
}

#[test]
fn a_cached_receipt_does_not_keep_a_refused_viewer_alive() {
    let streams = streams(&[(7, b"crashed on startup", true)]);
    let (control, sent) = mpsc::sync_channel(4);
    let attached = viewer(7, &streams, &control);
    let receipt = WeakViewer::from(attached.clone());
    assert!(receipt.upgrade().is_ok());
    drop(attached);
    assert_eq!(streams.lock().unwrap().occupied(), 0);
    assert_eq!(closes(&sent), [7]);
    assert!(matches!(
        receipt.upgrade(),
        Err(super::Error::Rejected {
            kind: RefusalKind::ViewerExpired,
            ..
        })
    ));
}

#[test]
fn output_on_an_unknown_channel_is_dropped_even_when_the_buffer_is_full() {
    let streams = streams(&[(7, b"", false)]);
    streams.lock().unwrap().total = TOTAL_LIMIT;
    let (control, _) = mpsc::sync_channel(4);
    let reader = reader(&streams, &control, 0);
    let stale = Frame {
        channel: 9,
        kind: 0,
        payload: b"late output".to_vec(),
    };
    assert_eq!(reader.receive(stale), Ok(()));
    assert_eq!(streams.lock().unwrap().total, TOTAL_LIMIT);
}

#[test]
fn an_attach_reply_after_its_request_timed_out_closes_the_channel() {
    let streams = streams(&[]);
    let (control, sent) = mpsc::sync_channel(4);
    let reader = reader(&streams, &control, 5);
    let reply = json!({"jsonrpc":"2.0","id":5,"result":{"channel":9}});
    let frame = Frame {
        channel: 0,
        kind: 0,
        payload: serde_json::to_vec(&reply).unwrap(),
    };
    assert_eq!(reader.receive(frame), Ok(()));
    assert!(streams.lock().unwrap().buffers.is_empty());
    assert_eq!(closes(&sent), [9]);
}

fn output(channel: u32, bytes: &[u8]) -> Frame {
    Frame {
        channel,
        kind: 0,
        payload: bytes.to_vec(),
    }
}

fn wire(frames: &[Frame]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for frame in frames {
        frame.write_to(&mut bytes).unwrap();
    }
    bytes
}

fn ended_by(link: &OnceLock<String>, streams: &Arc<Mutex<Streams>>, frames: &[Frame]) {
    let (control, _) = mpsc::sync_channel(4);
    reader(streams, &control, 0).run(link, wire(frames).as_slice());
}

#[test]
fn output_past_one_viewers_limit_ends_the_connection() {
    let full = vec![0; VIEW_LIMIT];
    let streams = streams(&[(7, full.as_slice(), false)]);
    let link = OnceLock::new();
    ended_by(&link, &streams, &[output(7, b"x")]);
    assert_eq!(
        link.get().map(String::as_str),
        Some("viewer output exceeded 1 MiB")
    );
    assert_eq!(streams.lock().unwrap().total, VIEW_LIMIT);
}

#[test]
fn output_past_the_total_limit_ends_the_connection() {
    let full = vec![0; VIEW_LIMIT];
    let mut entries: Vec<(u32, &[u8], bool)> = (1..=16).map(|c| (c, &full[..], false)).collect();
    entries.push((20, b"", false));
    let streams = streams(&entries);
    assert_eq!(streams.lock().unwrap().total, TOTAL_LIMIT);
    let link = OnceLock::new();
    ended_by(&link, &streams, &[output(20, b"x")]);
    assert_eq!(
        link.get().map(String::as_str),
        Some("buffered output exceeded 16 MiB")
    );
    assert_eq!(streams.lock().unwrap().total, TOTAL_LIMIT);
}

#[test]
fn output_that_reaches_a_limit_exactly_is_still_buffered() {
    let nearly = vec![0; VIEW_LIMIT - 1];
    let streams = streams(&[(7, nearly.as_slice(), false), (8, b"", false)]);
    streams.lock().unwrap().total = TOTAL_LIMIT - 2;
    let (control, _) = mpsc::sync_channel(4);
    let reader = reader(&streams, &control, 0);
    assert_eq!(reader.receive(output(7, b"x")), Ok(()));
    assert_eq!(reader.receive(output(8, b"y")), Ok(()));
    let held = streams.lock().unwrap();
    assert_eq!(held.buffers[&7].bytes.len(), VIEW_LIMIT);
    assert_eq!(held.total, TOTAL_LIMIT);
}

fn leased(
    streams: &Arc<Mutex<Streams>>,
    link: &Arc<OnceLock<String>>,
    control: &SyncSender<Frame>,
    input: SyncSender<Frame>,
) -> Viewer {
    Viewer {
        lease: Arc::new(Lease {
            channel: 7,
            streams: streams.clone(),
            control: control.clone(),
            link: link.clone(),
        }),
        initial_size: (80, 24),
        input,
        input_open: Arc::new(Mutex::new(true)),
    }
}

fn refused_as(result: &Result<(), Error>, expected: RefusalKind) -> bool {
    matches!(result, Err(Error::Rejected { kind, .. }) if *kind == expected)
}

#[test]
fn nothing_is_queued_for_a_viewer_once_the_connection_has_ended() {
    let streams = streams(&[(7, b"", false)]);
    let (control, sent) = mpsc::sync_channel(8);
    let (input, typed) = mpsc::sync_channel(8);
    let link = Arc::new(OnceLock::new());
    let viewer = leased(&streams, &link, &control, input);
    link.set("read failed: UnexpectedEof".into()).unwrap();
    let refusals = [
        viewer.focus(true),
        viewer.resize(100, 30),
        viewer.display(9, 18, "#eeeeee".into(), "#111111".into(), None),
        viewer.credit(10),
        viewer.input(b"typed".to_vec()),
        viewer.protocol_reply(b"reply".to_vec()),
        viewer.close(),
    ];
    for refusal in &refusals {
        assert!(
            refused_as(refusal, RefusalKind::Disconnected),
            "{refusal:?}"
        );
        assert!(
            matches!(refusal, Err(Error::Rejected { message, .. }) if message.contains("read failed: UnexpectedEof")),
            "{refusal:?}"
        );
    }
    assert!(sent.try_recv().is_err());
    assert!(typed.try_recv().is_err());
}

#[test]
fn a_full_queue_is_busy_on_a_live_connection_and_disconnected_on_an_ended_one() {
    let streams = streams(&[(7, b"", false)]);
    let (control, sent) = mpsc::sync_channel(1);
    let (input, _typed) = mpsc::sync_channel(1);
    let link = Arc::new(OnceLock::new());
    let viewer = leased(&streams, &link, &control, input);
    viewer.credit(10).unwrap();
    let full = viewer.focus(true);
    assert!(refused_as(&full, RefusalKind::Busy), "{full:?}");
    assert_eq!(sent.try_iter().count(), 1);
    viewer.credit(10).unwrap();
    link.set("write failed: BrokenPipe".into()).unwrap();
    let ended = viewer.focus(true);
    assert!(refused_as(&ended, RefusalKind::Disconnected), "{ended:?}");
    assert_eq!(sent.try_iter().count(), 1);
}
