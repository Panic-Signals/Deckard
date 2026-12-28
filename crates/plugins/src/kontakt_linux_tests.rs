use super::*;
use std::io::{BufRead, BufReader, ErrorKind};
use std::process::{Child, Command, Stdio};

#[test]
fn a_snapshot_path_is_sent_as_one_escaped_file_uri() {
    let path = Path::new("/Library/Rêve #2/100%\nPiano.nksn");
    assert_eq!(file_uri(path), "file:///Library/R%C3%AAve%20%232/100%25%0APiano.nksn\r\n");
}

const URI: &str = "file:///Factory/R%C3%AAve%20%232.nksn\r\n";

struct TestDisplay(Child);

impl Drop for TestDisplay {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct EditorTarget {
    conn: RustConnection,
    display: String,
    atoms: Atoms,
    host: Window,
    target: Window,
    other: Window,
    _server: TestDisplay,
}

impl EditorTarget {
    fn start() -> Option<Self> {
        // The Linux CI runner includes Xvfb. Local builds without it can still
        // run the rest of the suite. Never send test drags to the desktop.
        let mut server = match Command::new("Xvfb")
            .args(["-displayfd", "1", "-nolisten", "tcp", "-noreset"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => TestDisplay(child),
            Err(error) if error.kind() == ErrorKind::NotFound && std::env::var_os("CI").is_none() => {
                eprintln!("Skipping the Kontakt drag test because Xvfb is unavailable");
                return None;
            }
            Err(error) => panic!("Xvfb failed to start: {error}"),
        };
        let mut number = String::new();
        BufReader::new(server.0.stdout.take().unwrap()).read_line(&mut number).unwrap();
        assert!(number.trim().parse::<u16>().is_ok(), "Xvfb returned no display number");
        let display = format!(":{}", number.trim());
        let (conn, screen) = x11rb::connect(Some(&display)).unwrap();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let create = |parent, mapped, version| {
            let window = conn.generate_id().unwrap();
            conn.create_window(0, window, parent, 0, 0, 200, 200, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())
                .unwrap()
                .check()
                .unwrap();
            if let Some(version) = version {
                conn.change_property32(PropMode::REPLACE, window, atoms.XdndAware, AtomEnum::ATOM, &[version]).unwrap().check().unwrap();
            }
            if mapped {
                conn.map_window(window).unwrap().check().unwrap();
            }
            window
        };
        let root = conn.setup().roots[screen].root;
        let host = create(root, true, None);
        let target = create(create(host, true, None), true, Some(6));
        create(host, false, Some(5)); // An unmapped sibling is ineligible.
        create(host, true, Some(2)); // An old protocol version is ineligible.
        let other = create(root, true, Some(5));
        Some(Self { conn, display, atoms, host, target, other, _server: server })
    }

    fn drop_file(&self, mut handle: impl FnMut(Event)) -> XResult<()> {
        let (source, _) = x11rb::connect(Some(&self.display))?;
        drop_file(
            source,
            self.host,
            URI,
            &mut || {
                while let Some(event) = self.conn.poll_for_event().unwrap() {
                    handle(event);
                }
            },
            DropTimeouts { target: Duration::ZERO, status: Duration::from_secs(1), finished: Duration::from_secs(1) },
        )
    }

    fn owner(&self) -> Window {
        self.conn.get_selection_owner(self.atoms.XdndSelection).unwrap().reply().unwrap().owner
    }

    fn claim(&self, window: Window) {
        self.conn.set_selection_owner(window, self.atoms.XdndSelection, CURRENT_TIME).unwrap().check().unwrap();
    }

    fn reply(&self, source: Window, kind: Atom, accepted: bool) {
        let message = ClientMessageEvent::new(32, source, kind, [self.target, u32::from(accepted), self.atoms.XdndActionCopy, 0, 0]);
        self.conn.send_event(false, source, EventMask::NO_EVENT, message).unwrap().check().unwrap();
    }

    fn request_uri(&self, requestor: Window, property: Atom) {
        self.conn
            .convert_selection(requestor, self.atoms.XdndSelection, self.atoms.uri_list, property, CURRENT_TIME)
            .unwrap()
            .check()
            .unwrap();
    }

    fn assert_source_destroyed(&self, source: Window, expected_owner: Window) {
        assert_ne!(source, NONE);
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.conn.get_geometry(source).unwrap().reply().is_ok() {
            assert!(Instant::now() < deadline, "drag source stayed alive");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(self.owner(), expected_owner);
    }
}

#[test]
fn nested_editor_receives_the_uri_even_when_wine_reports_failed_completion() {
    let Some(editor) = EditorTarget::start() else { return };
    let mut source = NONE;
    let mut position_pending = false;
    let mut received = false;
    editor
        .drop_file(|event| match event {
            Event::ClientMessage(message) => {
                assert_eq!(message.window, editor.target);
                let data = message.data.as_data32();
                if message.type_ == editor.atoms.XdndEnter {
                    source = data[0];
                    assert_eq!(data[1] >> 24, 5);
                    assert_eq!(data[2], editor.atoms.uri_list);
                    editor.request_uri(editor.target, NONE);
                } else if message.type_ == editor.atoms.XdndPosition {
                    assert_eq!(data[0], source);
                    position_pending = true;
                    if received {
                        editor.reply(source, editor.atoms.XdndStatus, true);
                    }
                } else if message.type_ == editor.atoms.XdndDrop {
                    assert_eq!(data[0], source);
                    assert!(received);
                    editor.reply(source, editor.atoms.XdndFinished, false);
                }
            }
            Event::SelectionNotify(event) => {
                assert_eq!(event.requestor, editor.target);
                assert_eq!(event.property, editor.atoms.uri_list);
                let value =
                    editor.conn.get_property(true, editor.target, event.property, editor.atoms.uri_list, 0, 1024).unwrap().reply().unwrap();
                assert_eq!(value.value, URI.as_bytes());
                received = true;
                if position_pending {
                    editor.reply(source, editor.atoms.XdndStatus, true);
                }
            }
            _ => {}
        })
        .unwrap();
    assert!(received);
    editor.assert_source_destroyed(source, NONE);
}

#[test]
fn the_drop_supplies_the_uri_while_the_editor_pump_waits_for_it() {
    let Some(editor) = EditorTarget::start() else { return };
    let mut source = NONE;
    let mut received = false;
    editor
        .drop_file(|event| {
            let Event::ClientMessage(message) = event else { return };
            source = message.data.as_data32()[0];
            if message.type_ == editor.atoms.XdndEnter {
                // Model a synchronous editor callback that cannot return until
                // Wine has imported the URI. Poll its X connection as Wine does.
                editor.request_uri(editor.target, NONE);
                let deadline = Instant::now() + Duration::from_millis(750);
                loop {
                    match editor.conn.poll_for_event().unwrap() {
                        Some(Event::SelectionNotify(event)) => {
                            assert_eq!(event.property, editor.atoms.uri_list);
                            let value = editor
                                .conn
                                .get_property(true, editor.target, event.property, editor.atoms.uri_list, 0, 1024)
                                .unwrap()
                                .reply()
                                .unwrap();
                            assert_eq!(value.value, URI.as_bytes());
                            received = true;
                            break;
                        }
                        Some(Event::ClientMessage(position)) if position.type_ == editor.atoms.XdndPosition => {
                            // XdndPosition can arrive while Wine is still importing.
                            // The source can process this reply after sending the URI.
                            editor.reply(source, editor.atoms.XdndStatus, true);
                        }
                        _ => {
                            assert!(Instant::now() < deadline, "URI reply stalled inside the editor pump");
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                }
            } else if message.type_ == editor.atoms.XdndPosition {
                editor.reply(source, editor.atoms.XdndStatus, true);
            } else if message.type_ == editor.atoms.XdndDrop {
                assert!(received);
                editor.reply(source, editor.atoms.XdndFinished, false);
            }
        })
        .unwrap();
    editor.assert_source_destroyed(source, NONE);
}

#[test]
fn wine_can_accept_the_last_rack_position_on_drag_over() {
    let Some(editor) = EditorTarget::start() else { return };
    let rack_position = (100 << 16) | 100;
    let mut source = NONE;
    let mut last_position = None;
    let mut pending = None;
    let mut received = false;
    let mut accepted = false;
    editor
        .drop_file(|event| {
            let position = match event {
                Event::ClientMessage(message) if message.type_ == editor.atoms.XdndEnter => {
                    source = message.data.as_data32()[0];
                    editor.request_uri(editor.target, NONE);
                    None
                }
                Event::ClientMessage(message) if message.type_ == editor.atoms.XdndPosition => {
                    let point = message.data.as_data32()[2];
                    if received {
                        Some(point)
                    } else {
                        assert!(pending.replace(point).is_none());
                        None
                    }
                }
                Event::SelectionNotify(event) => {
                    assert_eq!(event.property, editor.atoms.uri_list);
                    received = true;
                    pending.take()
                }
                Event::ClientMessage(message) if message.type_ == editor.atoms.XdndDrop => {
                    assert!(accepted && received);
                    editor.reply(source, editor.atoms.XdndFinished, false);
                    None
                }
                _ => None,
            };
            if let Some(point) = position {
                // Wine ignores DragEnter's effect. Only DragOver at the same
                // rack position accepts the file in this fixture.
                accepted = point == rack_position && last_position == Some(point);
                last_position = Some(point);
                editor.reply(source, editor.atoms.XdndStatus, accepted);
            }
        })
        .unwrap();
    editor.assert_source_destroyed(source, NONE);
}

#[test]
fn an_unmapped_editor_has_no_drop_target() {
    let Some(editor) = EditorTarget::start() else { return };
    editor.conn.unmap_window(editor.target).unwrap().check().unwrap();
    let result = editor.drop_file(|event| panic!("Unexpected event without a target: {event:?}"));
    assert!(result.unwrap_err().to_string().contains("no file drop target"));
    assert_eq!(editor.owner(), NONE);
}

#[test]
fn saved_snapshot_state_can_arrive_after_the_first_read() {
    let empty = crate::state::State { component: vec![1], controller: vec![1, 2, 3, 4] };
    let loaded = crate::state::State { component: vec![1, 2, 3], controller: vec![5] };
    let mut states = [empty, loaded.clone()].into_iter();
    assert_eq!(wait_for_loaded_state(1, Duration::from_secs(2), || states.next().unwrap()).unwrap(), loaded);
}

#[test]
fn controller_growth_does_not_count_as_loaded_snapshot_state() {
    let state = crate::state::State { component: vec![1], controller: vec![1, 2, 3, 4] };
    assert_eq!(wait_for_loaded_state(1, Duration::ZERO, || state.clone()).unwrap_err(), crate::kontakt::NOT_OPENED);
}

#[test]
fn an_existing_drag_keeps_its_selection_and_receives_no_selection_clear() {
    let Some(editor) = EditorTarget::start() else { return };
    editor.claim(editor.other);
    let mut cleared = false;
    let result = editor.drop_file(|event| cleared |= matches!(event, Event::SelectionClear(_)));
    assert_eq!(editor.owner(), editor.other);
    assert!(!cleared && !matches!(editor.conn.poll_for_event().unwrap(), Some(Event::SelectionClear(_))));
    assert!(result.unwrap_err().to_string().contains("already owns"));
}

#[test]
fn completion_without_a_uri_request_is_rejected() {
    let Some(editor) = EditorTarget::start() else { return };
    let mut source = NONE;
    let result = editor.drop_file(|event| {
        if let Event::ClientMessage(message) = event {
            source = message.data.as_data32()[0];
            if message.type_ == editor.atoms.XdndPosition {
                editor.reply(source, editor.atoms.XdndStatus, true);
            } else if message.type_ == editor.atoms.XdndDrop {
                editor.reply(source, editor.atoms.XdndFinished, false);
            }
        }
    });
    assert!(result.unwrap_err().to_string().contains("did not receive"));
    editor.assert_source_destroyed(source, NONE);
}

#[test]
fn a_uri_request_from_another_window_cannot_complete_the_drop() {
    let Some(editor) = EditorTarget::start() else { return };
    let mut source = NONE;
    let result = editor.drop_file(|event| match event {
        Event::ClientMessage(message) => {
            source = message.data.as_data32()[0];
            if message.type_ == editor.atoms.XdndPosition {
                editor.reply(source, editor.atoms.XdndStatus, true);
            } else if message.type_ == editor.atoms.XdndDrop {
                editor.request_uri(editor.other, editor.atoms.uri_list);
            }
        }
        Event::SelectionNotify(event) => {
            assert_eq!(event.requestor, editor.other);
            assert_eq!(event.property, NONE);
            editor.reply(source, editor.atoms.XdndFinished, true);
        }
        _ => {}
    });
    assert!(result.unwrap_err().to_string().contains("did not receive"));
    editor.assert_source_destroyed(source, NONE);
}

#[test]
fn losing_the_selection_preserves_the_new_owner() {
    let Some(editor) = EditorTarget::start() else { return };
    let mut source = NONE;
    let result = editor.drop_file(|event| {
        if let Event::ClientMessage(message) = event
            && message.type_ == editor.atoms.XdndPosition
        {
            source = message.data.as_data32()[0];
            editor.claim(editor.other);
            editor.reply(source, editor.atoms.XdndStatus, true);
        }
    });
    assert!(result.unwrap_err().to_string().contains("another drag took"));
    editor.assert_source_destroyed(source, editor.other);
}

#[test]
fn rejection_or_silence_cancels_the_drag_and_releases_the_selection() {
    for reject in [true, false] {
        let Some(editor) = EditorTarget::start() else { return };
        let mut source = NONE;
        let mut left = false;
        let result = editor.drop_file(|event| {
            let Event::ClientMessage(message) = event else { return };
            if message.type_ == editor.atoms.XdndPosition {
                source = message.data.as_data32()[0];
                if reject {
                    editor.reply(source, editor.atoms.XdndStatus, false);
                }
            } else if message.type_ == editor.atoms.XdndLeave {
                left = true;
            }
        });
        let error = result.unwrap_err().to_string();
        let expected = if reject { "rejected the file" } else { "did not respond" };
        assert!(error.contains(expected), "{error}");
        editor.assert_source_destroyed(source, NONE);
        assert!(
            left || matches!(
                editor.conn.poll_for_event().unwrap(),
                Some(Event::ClientMessage(message)) if message.type_ == editor.atoms.XdndLeave
            )
        );
    }
}
