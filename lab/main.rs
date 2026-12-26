// Does a TCP read that times out lose bytes, or write past the read? One pair of threads per connection.
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
static READS: AtomicU64 = AtomicU64::new(0);
static TIMEOUTS: AtomicU64 = AtomicU64::new(0);
static LOST: AtomicU64 = AtomicU64::new(0);
static LATE: AtomicU64 = AtomicU64::new(0);
fn pair(seed: u64, end: Instant, timeout: bool, top: u64) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut tx = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    tx.set_nodelay(true).unwrap();
    let mut rx = l.accept().unwrap().0;
    if timeout { rx.set_read_timeout(Some(Duration::from_millis(5))).unwrap() } else { rx.set_nonblocking(true).unwrap() }
    let w = std::thread::spawn(move || {
        let (mut n, mut r) = (0u32, seed | 1);
        while Instant::now() < end {
            // eight-byte messages: a marker and a number
            let mut m = [0xA5u8; 8]; m[4..].copy_from_slice(&n.to_be_bytes());
            if tx.write_all(&m).is_err() { return n; }
            n += 1;
            r ^= r << 13; r ^= r >> 7; r ^= r << 17;
            let t = Instant::now(); let gap = Duration::from_micros(500 + r % top);
            std::thread::sleep(gap.saturating_sub(Duration::from_millis(2)));
            while t.elapsed() < gap { std::thread::yield_now() }
        }
        n
    });
    let (mut next, mut have) = (0u32, Vec::<u8>::new());
    let stop = end + Duration::from_secs(1);
    while Instant::now() < stop {
        let mut buf = vec![0x11u8; 8192];
        READS.fetch_add(1, Relaxed);
        match rx.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                have.extend_from_slice(&buf[..n]);
                while have.len() >= 8 {
                    let m: Vec<u8> = have.drain(..8).collect();
                    let got = u32::from_be_bytes(m[4..].try_into().unwrap());
                    if m[..4] != [0xA5; 4] { LOST.fetch_add(1, Relaxed); println!("stream out of step"); return; }
                    if got != next { LOST.fetch_add((got - next) as u64, Relaxed); println!("message {next} never came, next was {got}"); }
                    next = got + 1;
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                TIMEOUTS.fetch_add(1, Relaxed);
                if buf.iter().any(|b| *b != 0x11) { LATE.fetch_add(1, Relaxed); println!("a read that timed out had filled its buffer: {:02x?}", &buf[..16]); }
                if !timeout { std::thread::sleep(Duration::from_millis(1)) }
            }
            Err(e) => { println!("read: {e}"); LOST.fetch_add(1, Relaxed); break; }
        }
    }
    let sent = w.join().unwrap();
    if next != sent { println!("sent {sent}, last got {next}"); }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (secs, pairs, timeout) = (a[1].parse().unwrap(), a[2].parse::<u64>().unwrap(), a[3] == "timeout");
    // how long a 5 ms timeout really lasts here
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let _tx = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let mut rx = l.accept().unwrap().0;
    rx.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
    let mut w: Vec<_> = (0..60).map(|_| { let t = Instant::now(); let _ = rx.read(&mut [0u8; 8]); t.elapsed().as_micros() as u64 }).collect();
    w.sort();
    let top: u64 = if a[4] == "auto" { w[30] * 2 } else { a[4].parse().unwrap() };
    println!("WAIT min={} median={} max={} us, gaps up to {top} us", w[0], w[30], w[59]);
    let end = Instant::now() + Duration::from_secs(secs);
    let ts: Vec<_> = (0..pairs).map(|i| std::thread::spawn(move || pair(0x9E3779B97F4A7C15u64.wrapping_mul(i + 1), end, timeout, top))).collect();
    for t in ts { let _ = t.join(); }
    println!("LAB gaps={} mode={} pairs={pairs} reads={} timed_out={} lost={} filled_after_timeout={}", a[4], a[3], READS.load(Relaxed), TIMEOUTS.load(Relaxed), LOST.load(Relaxed), LATE.load(Relaxed));
}
