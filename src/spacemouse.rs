use std::{
    io::{self, Read},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};

const PACKET_LEN: usize = 32;
const RETRY: Duration = Duration::from_secs(2);
const MAX_AGE: Duration = Duration::from_millis(150);

#[derive(Default)]
struct Pending {
    enabled: bool,
    axes: [f32; 6],
    latest: Option<Instant>,
}

pub struct SpaceMouse {
    pending: Arc<Mutex<Pending>>,
    target: Option<PathBuf>,
}

impl SpaceMouse {
    pub fn new(ctx: &eframe::egui::Context) -> Self {
        let pending = Arc::new(Mutex::new(Pending::default()));
        let weak = Arc::downgrade(&pending);
        let ctx = ctx.clone();
        let socket = std::env::var_os("SPNAV_SOCKET")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/var/run/spnav.sock"));
        let _ = thread::Builder::new()
            .name("spacemouse".into())
            .spawn(move || {
                while weak.strong_count() != 0 {
                    if let Ok(stream) = UnixStream::connect(&socket) {
                        receive(stream, &weak, || ctx.request_repaint());
                    }
                    thread::sleep(RETRY);
                }
            });
        Self {
            pending,
            target: None,
        }
    }

    pub fn take_motion(&mut self, target: Option<&Path>) -> Option<[f32; 6]> {
        let mut pending = self.pending.lock().ok()?;
        pending.enabled = target.is_some();
        let latest = pending.latest.take();
        let axes = std::mem::take(&mut pending.axes);
        if self.target.as_deref() != target {
            self.target = target.map(Path::to_owned);
            return None;
        }
        latest
            .filter(|time| time.elapsed() <= MAX_AGE)
            .map(|_| axes)
    }
}

fn receive(mut socket: UnixStream, pending: &Weak<Mutex<Pending>>, wake: impl Fn()) {
    if socket.set_read_timeout(Some(RETRY)).is_err() {
        return;
    }
    let mut packet = [0; PACKET_LEN];
    let mut filled = 0;
    while pending.strong_count() != 0 {
        match socket.read(&mut packet[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
        if filled != PACKET_LEN {
            continue;
        }
        filled = 0;
        if let Some(axes) = motion(&packet)
            && let Some(pending) = pending.upgrade()
            && let Ok(mut state) = pending.lock()
            && state.enabled
        {
            if state.latest.is_some_and(|time| time.elapsed() > MAX_AGE) {
                state.axes = [0.0; 6];
            }
            for (sum, axis) in state.axes.iter_mut().zip(axes) {
                *sum = (*sum + axis).clamp(-2.0, 2.0);
            }
            state.latest = Some(Instant::now());
            drop(state);
            wake();
        }
    }
}

// spacenavd native protocol v0: event type, six axes and period in ms, all
// int32 in host byte order. Motion is type 0; buttons aren't mapped yet.
fn motion(packet: &[u8; PACKET_LEN]) -> Option<[f32; 6]> {
    let word = |i: usize| i32::from_ne_bytes(packet[i * 4..][..4].try_into().unwrap());
    if word(0) != 0 {
        return None;
    }
    let period = word(7);
    let seconds = if period <= 0 {
        0.016
    } else {
        period.min(50) as f32 / 1000.0
    };
    let axes = std::array::from_fn(|i| (word(i + 1).clamp(-500, 500) as f32 / 350.0) * seconds);
    axes.iter().any(|&axis| axis != 0.0).then_some(axes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, sync::mpsc};

    fn event(words: [i32; 8]) -> [u8; PACKET_LEN] {
        let mut packet = [0; PACKET_LEN];
        for (out, word) in packet.chunks_exact_mut(4).zip(words) {
            out.copy_from_slice(&word.to_ne_bytes());
        }
        packet
    }

    #[test]
    fn motion_is_bounded_and_button_events_are_ignored() {
        assert!(motion(&event([1, 350, 0, 0, 0, 0, 0, 16])).is_none());
        assert!(motion(&[0; PACKET_LEN]).is_none());
        let input = event([0, i32::MAX, i32::MIN, 0, 0, 0, 0, i32::MAX]);
        let axes = motion(&input).unwrap();
        assert!(axes[0] > 0.05 && axes[0] < 0.08);
        assert_eq!(axes[0], -axes[1]);
    }

    #[test]
    fn fragmented_daemon_event_wakes_active_view_and_is_not_replayed() {
        let (mut client, socket) = UnixStream::pair().unwrap();
        let mut mouse = SpaceMouse {
            pending: Arc::default(),
            target: None,
        };
        let path = Path::new("one.step");
        assert!(mouse.take_motion(Some(path)).is_none());
        let weak = Arc::downgrade(&mouse.pending);
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            receive(socket, &weak, || tx.send(()).unwrap());
        });
        let packet = event([0, 350, 0, -350, 0, 0, 0, 20]);
        client.write_all(&packet[..5]).unwrap();
        client.write_all(&packet[5..]).unwrap();
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        let axes = mouse.take_motion(Some(path)).unwrap();
        assert_eq!(axes, [0.02, 0.0, -0.02, 0.0, 0.0, 0.0]);
        assert!(mouse.take_motion(Some(path)).is_none());
        client.write_all(&packet).unwrap();
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(mouse.take_motion(Some(Path::new("two.step"))).is_none());
        assert!(mouse.take_motion(None).is_none());
        drop(client);
        thread.join().unwrap();
    }
}
