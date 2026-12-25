use super::*;

#[test]
fn only_local_files_in_uri_order() {
    let drag = b"# files\r\nfile:///tmp/Big%20Beat.WAV\r\nhttps://localhost/test.wav\r\nfile://remote/tmp/no\r\nfile:///tmp/a%23b.mp3\r\n";
    assert_eq!(paths(drag), [PathBuf::from("/tmp/Big Beat.WAV"), PathBuf::from("/tmp/a#b.mp3")]);
}

use std::io::Write;
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_data_device::Event, wl_surface::WlSurface};

delegate_noop!(State: WlCompositor);
delegate_noop!(State: ignore WlRegistry);
delegate_noop!(State: ignore WlSurface);

// Use real client proxies on a private socket. Inject the compositor's events
// directly so the tests need neither a display nor an egui window.
struct Drag {
    receiver: Receiver,
    surface: WlSurface,
    offer: WlDataOffer,
    conn: Connection,
    _peer: UnixStream,
}

impl Drag {
    fn new(mime: &str) -> Self {
        let (socket, peer) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(socket).unwrap();
        let queue = conn.new_event_queue::<State>();
        let qh = queue.handle();
        let registry = conn.display().get_registry(&qh, ());
        let manager: WlDataDeviceManager = registry.bind(1, 3, &qh, ());
        let seat: WlSeat = registry.bind(2, 3, &qh, ());
        let compositor: WlCompositor = registry.bind(3, 1, &qh, ());
        let surface = compositor.create_surface(&qh, ());
        let device = manager.get_data_device(&seat, &qh, ());
        let mut state = State { surface: surface.id().as_ptr() as usize, hover: None, transfer: None };
        // Stand in for the offer normally created by the server's data_offer event.
        let offer: WlDataOffer = registry.bind(4, 3, &qh, AtomicBool::new(false));
        let event = wl_data_offer::Event::Offer { mime_type: mime.into() };
        State::event(&mut state, &offer, event, offer.data::<AtomicBool>().unwrap(), &conn, &qh);
        Self { receiver: Receiver { queue, device, state }, surface, offer, conn, _peer: peer }
    }

    fn send(&mut self, event: Event) {
        let r = &mut self.receiver;
        State::event(&mut r.state, &r.device, event, &(), &self.conn, &r.queue.handle());
    }

    fn enter(&mut self) {
        self.send(Event::Enter { serial: 1, surface: self.surface.clone(), x: 12.0, y: 34.0, id: Some(self.offer.clone()) });
    }
}

#[test]
fn file_drop_keeps_release_position_until_the_uri_list_is_complete() {
    let ctx = Context::default();
    let mut drag = Drag::new(URI_LIST);
    drag.enter();
    assert_eq!(drag.receiver.poll(&ctx), Some((Some(Pos2::new(12.0, 34.0)), vec![])));
    drag.send(Event::Motion { time: 2, x: 42.0, y: 56.0 });
    drag.send(Event::Drop);
    drag.send(Event::Leave);
    let at = Some(Pos2::new(42.0, 56.0));
    assert_eq!(drag.receiver.poll(&ctx), Some((at, vec![])));

    // Supply the source stream locally in place of the fd sent to the compositor.
    let (input, mut writer) = UnixStream::pair().unwrap();
    input.set_nonblocking(true).unwrap();
    drag.receiver.state.transfer.as_mut().unwrap().input = input;
    writer.write_all(b"file:///tmp/kick.").unwrap();
    assert_eq!(drag.receiver.poll(&ctx), Some((at, vec![])));
    writer.write_all(b"wav\r\nfile:///tmp/bass.mp3\r\n").unwrap();
    drop(writer);
    assert_eq!(drag.receiver.poll(&ctx), Some((at, vec!["/tmp/kick.wav".into(), "/tmp/bass.mp3".into()])));
    assert_eq!(drag.receiver.poll(&ctx), None);
}

#[test]
fn leaving_without_dropping_cancels_hover() {
    let mut drag = Drag::new(URI_LIST);
    drag.enter();
    drag.send(Event::Leave);
    drag.send(Event::Drop);
    assert_eq!(drag.receiver.poll(&Context::default()), None);
}

#[test]
fn other_surfaces_and_plain_text_do_not_accept_drops() {
    let mut other = Drag::new(URI_LIST);
    other.receiver.state.surface = 0;
    for mut drag in [other, Drag::new("text/plain")] {
        drag.enter();
        assert_eq!(drag.receiver.poll(&Context::default()), None);
    }
}
