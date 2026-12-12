use phemeral_core::{Conversation as Peer, Error, Progress};
use tempfile::TempDir;

fn peers() -> (TempDir, Peer, Peer) {
    let dir = tempfile::tempdir().unwrap();
    let alice = Peer::create(dir.path().join("alice")).unwrap();
    let bob = Peer::create(dir.path().join("bob")).unwrap();
    (dir, alice, bob)
}
fn capacity(a: &Peer, b: &Peer, x: usize, y: usize) {
    for (peer, n) in [(a, x), (b, y)] {
        let status = peer.status().unwrap();
        assert_eq!(status.remaining, n);
        assert_eq!(status.can_send, n > 0);
    }
}
fn scan(b: &mut Peer, frames: &[Vec<u8>]) -> Vec<u8> {
    for (i, f) in frames.iter().enumerate() {
        match b.scan(f).unwrap() {
            Progress::Scanning { received, total } => {
                assert_eq!(received, i + 1);
                assert_eq!(total, frames.len())
            }
            Progress::Confirm(reply) => {
                assert_eq!(i + 1, frames.len());
                return reply;
            }
        }
    }
    panic!("missing reverse confirmation")
}
fn pair(a: &mut Peer, b: &mut Peer, x: u16, y: u16) {
    let frames = a.start(x, y).unwrap();
    let reply = scan(b, &frames);
    let ack = a.confirm(&reply).unwrap();
    b.finish(&ack).unwrap();
}
#[test]
fn first_conversation() {
    let (dir, mut alice, mut bob) = peers();
    let mut frames = alice.start(2, 1).unwrap();
    let last = frames.pop().unwrap();
    for frame in frames.iter().rev() {
        assert!(matches!(bob.scan(frame), Ok(Progress::Scanning { .. })));
    }
    for p in [&mut alice, &mut bob] {
        assert_eq!(p.prepare("Too soon"), Err(Error::NotPaired));
    }
    let Progress::Confirm(reply) = bob.scan(&last).unwrap() else {
        panic!("incomplete transfer")
    };
    let ack = alice.confirm(&reply).unwrap();
    assert_eq!(bob.prepare("Too soon"), Err(Error::NotPaired));
    bob.finish(&ack).unwrap();
    let id = alice.name_contact("Bob").unwrap();
    assert_eq!(id, bob.name_contact("Alice").unwrap());
    capacity(&alice, &bob, 2, 1);
    let first = alice.prepare("Made it.").unwrap();
    assert_eq!(bob.open(&first).unwrap(), "Made it.");
    assert_eq!(bob.open(&first), Err(Error::Rejected));
    capacity(&alice, &bob, 1, 1);
    let second = alice.prepare("Meet at six?").unwrap();
    let mut corrupt = second.clone();
    corrupt[40] ^= 1;
    assert_eq!(bob.open(&corrupt), Err(Error::Rejected));
    assert_eq!(bob.open(&second).unwrap(), "Meet at six?");
    assert_eq!(alice.prepare("Again"), Err(Error::Exhausted));
    capacity(&alice, &bob, 0, 1);
    let response = bob.prepare("Six works.").unwrap();
    assert_eq!(alice.open(&response).unwrap(), "Six works.");
    capacity(&alice, &bob, 0, 0);
    drop((alice, bob));
    let mut alice = Peer::resume(dir.path().join("alice")).unwrap();
    let mut bob = Peer::resume(dir.path().join("bob")).unwrap();
    capacity(&alice, &bob, 0, 0);
    assert_eq!(alice.status().unwrap().name.as_deref(), Some("Bob"));
    assert_eq!(bob.status().unwrap().name.as_deref(), Some("Alice"));
    assert_eq!(bob.open(&first), Err(Error::Rejected));
    pair(&mut alice, &mut bob, 1, 1);
    capacity(&alice, &bob, 1, 1);
    assert_eq!(alice.status().unwrap().id, id);
    assert_eq!(bob.status().unwrap().id, id);
    let last = alice.prepare("See you there.").unwrap();
    assert_eq!(bob.open(&last).unwrap(), "See you there.");
    capacity(&alice, &bob, 0, 1);
}
#[test]
fn dropped_reordered_and_crossed_sends() {
    let (_d, mut a, mut b) = peers();
    pair(&mut a, &mut b, 3, 1);
    drop(a.prepare("lost").unwrap());
    let early = a.prepare("early").unwrap();
    let late = a.prepare("late").unwrap();
    let crossed = b.prepare("crossed").unwrap();
    capacity(&a, &b, 0, 0);
    assert_eq!(b.open(&late).unwrap(), "late");
    assert_eq!(a.open(&crossed).unwrap(), "crossed");
    assert_eq!(b.open(&early).unwrap(), "early");
}
#[test]
fn early_topup_preserves_unused_slots_and_inflight_messages() {
    let (_d, mut a, mut b) = peers();
    pair(&mut a, &mut b, 1, 2);
    let delayed = a.prepare("old").unwrap();
    let frames = a.start(1, 1).unwrap();
    let reply = scan(&mut b, &frames);
    let ack = a.confirm(&reply).unwrap();
    b.finish(&ack).unwrap();
    assert!(b.finish(&ack).is_err());
    assert!(a.confirm(&reply).unwrap() == ack);
    capacity(&a, &b, 1, 3);
    assert_eq!(b.open(&delayed).unwrap(), "old");
    for _ in 0..3 {
        assert_eq!(a.open(&b.prepare("Hi").unwrap()).unwrap(), "Hi");
    }
}
#[test]
fn recover_pending_and_reject_recorded_confirmation_on_new_device() {
    let (d, mut a, mut b) = peers();
    let frames = a.start(1, 1).unwrap();
    let reply = scan(&mut b, &frames);
    drop((a, b));
    let mut a = Peer::resume(d.path().join("alice")).unwrap();
    let mut b = Peer::resume(d.path().join("bob")).unwrap();
    assert!(a.redisplay().unwrap() == frames);
    assert!(b.reply().unwrap() == reply);
    let mut forged = reply.clone();
    forged[22] ^= 1;
    assert!(a.confirm(&forged).is_err());
    let ack = a.confirm(&reply).unwrap();
    assert!(b.finish(&forged).is_err());
    b.finish(&ack).unwrap();
    let mut other = Peer::create(d.path().join("other")).unwrap();
    let different = scan(&mut other, &frames);
    assert!(a.confirm(&different).is_err());
    assert!(other.finish(&ack).is_err());
    assert_eq!(other.prepare("replay"), Err(Error::NotPaired));
}
#[test]
fn missing_corrupt_or_busy_store_fails_closed() {
    let (d, mut a, mut b) = peers();
    pair(&mut a, &mut b, 1, 1);
    let path = d.path().join("alice");
    assert!(Peer::resume(&path).is_err());
    assert!(Peer::create(&path).is_err());
    let state = path.join("state");
    std::fs::write(&state, b"broken").unwrap();
    assert_eq!(a.prepare("hi"), Err(Error::Storage));
    std::fs::remove_file(state).unwrap();
    assert_eq!(a.prepare("hi"), Err(Error::Storage));
    drop(a);
    assert!(Peer::resume(path).is_err());
}

#[test]
fn valid_camera_checksums_do_not_authorize_a_modified_topup() {
    use phemeral_optical::{Scan, Scanner, split};
    let (_dir, mut a, mut b) = peers();
    pair(&mut a, &mut b, 1, 1);
    let original = a.start(1, 1).unwrap();
    let mut camera = Scanner::default();
    let mut payload = original
        .iter()
        .find_map(|frame| match camera.accept(frame).unwrap() {
            Scan::Complete(data) => Some(data),
            _ => None,
        })
        .unwrap();
    // Simulate a changed transfer without inspecting any private peer state.
    let n = payload.len();
    payload[n - 1] ^= 1;
    let mut forged = split(&payload).unwrap();
    let last = forged.pop().unwrap();
    for frame in forged {
        assert!(matches!(b.scan(&frame), Ok(Progress::Scanning { .. })));
    }
    assert!(matches!(b.scan(&last), Err(Error::Rejected)));
    capacity(&a, &b, 1, 1);
    let reply = scan(&mut b, &original);
    b.finish(&a.confirm(&reply).unwrap()).unwrap();
    capacity(&a, &b, 2, 2);
}
