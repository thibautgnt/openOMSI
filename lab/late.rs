// After a recv that ended with error 997, does Windows still write into its buffer?
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
static TIMEOUTS: AtomicU64 = AtomicU64::new(0);
static PENDING: AtomicU64 = AtomicU64::new(0);
static WRITTEN: AtomicU64 = AtomicU64::new(0);
static MISSING: AtomicU64 = AtomicU64::new(0);
static RECEIVED: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
fn wait_readable(s: &TcpStream) {
    use std::os::windows::io::AsRawSocket;
    #[repr(C)]
    struct Fd { fd: usize, events: i16, revents: i16 }
    #[link(name = "ws2_32")]
    extern "system" { fn WSAPoll(fds: *mut Fd, n: u32, ms: i32) -> i32; }
    let mut f = Fd { fd: s.as_raw_socket() as usize, events: 0x100, revents: 0 };
    unsafe { WSAPoll(&mut f, 1, 5); }
}
#[cfg(not(windows))]
fn wait_readable(_: &TcpStream) { std::thread::sleep(Duration::from_millis(1)) }

fn pair(id: u64, end: Instant, timeout: bool) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut tx = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    tx.set_nodelay(true).unwrap();
    let mut rx = l.accept().unwrap().0;
    if timeout { rx.set_read_timeout(Some(Duration::from_millis(5))).unwrap() } else { rx.set_nonblocking(true).unwrap() }
    let w = std::thread::spawn(move || {
        let (mut n, mut r) = (0u32, 0x9E3779B97F4A7C15u64.wrapping_mul(id + 1) | 1);
        while Instant::now() < end {
            let mut m = [0xA5u8; 8];
            m[4..].copy_from_slice(&n.to_be_bytes());
            if tx.write_all(&m).is_err() { return n; }
            n += 1;
            r ^= r << 13; r ^= r >> 7; r ^= r << 17;
            let t = Instant::now();
            let gap = Duration::from_micros(500 + r % 20000);
            while t.elapsed() < gap { std::thread::sleep(Duration::ZERO) }
        }
        n
    });
    let (mut next, mut have) = (0u32, Vec::<u8>::new());
    let stop = end + Duration::from_secs(1);
    while Instant::now() < stop {
        let mut buf = vec![0x11u8; 4096];
        match rx.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => have.extend_from_slice(&buf[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                TIMEOUTS.fetch_add(1, Relaxed);
                if !timeout { wait_readable(&rx) }
            }
            Err(e) => {
                PENDING.fetch_add(1, Relaxed);
                let p = buf.as_ptr();
                let first = |i: usize| unsafe { std::ptr::read_volatile(p.add(i)) };
                let at_once = first(0) != 0x11;
                let t = Instant::now();
                while first(0) == 0x11 && t.elapsed() < Duration::from_millis(500) { std::hint::spin_loop() }
                let got = first(0) != 0x11;
                if got && !at_once { WRITTEN.fetch_add(1, Relaxed); }
                println!("ERROR {:?}: filled when it returned: {at_once}, filled later: {} after {} us, bytes {:02x?}, expected message {next}", e.raw_os_error(), got && !at_once, t.elapsed().as_micros(), (0..12).map(first).collect::<Vec<_>>());
                std::mem::forget(buf);
            }
        }
        while have.len() >= 8 {
            let m: Vec<u8> = have.drain(..8).collect();
            let got = u32::from_be_bytes(m[4..].try_into().unwrap());
            RECEIVED.fetch_add(1, Relaxed);
            if got != next { MISSING.fetch_add(got.wrapping_sub(next) as u64, Relaxed); println!("MISSING from {next} to {got}"); }
            next = got + 1;
        }
    }
    drop(rx);
    let _ = w.join();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let end = Instant::now() + Duration::from_secs(a[1].parse().unwrap());
    let timeout = a[3] == "timeout";
    let ts: Vec<_> = (0..a[2].parse::<u64>().unwrap()).map(|i| std::thread::spawn(move || pair(i, end, timeout))).collect();
    for t in ts { let _ = t.join(); }
    println!("LAB late mode={} received={} timed_out={} other_errors={} written_after_return={} missing={}", a[3], RECEIVED.load(Relaxed), TIMEOUTS.load(Relaxed), PENDING.load(Relaxed), WRITTEN.load(Relaxed), MISSING.load(Relaxed));
}
