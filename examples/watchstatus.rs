//! Debug helper: polls the receiver status for 30 s and prints every byte that changes.
//! Run it and press the mouse's DPI button a few times.
use dpi_switcher::device::Receiver;
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    let mut rx = Receiver::open(dpi_switcher::model::Model::default().usb())?;
    let mut last: Option<Vec<u8>> = None;
    let start = Instant::now();
    println!("Watching for 30 s. Press the DPI button a few times, a second or two apart.");
    while start.elapsed() < Duration::from_secs(30) {
        if let Ok(now) = rx.raw_status() {
            // Bytes 23.. are sometimes stale buffer contents; only the first 23 are trusted.
            let now = now[..23.min(now.len())].to_vec();
            if let Some(prev) = &last {
                let diff: Vec<String> = (0..now.len())
                    .filter(|&i| i != 4 && prev.get(i) != now.get(i))
                    .map(|i| format!("byte {i}: {:02x} -> {:02x}", prev[i], now[i]))
                    .collect();
                if !diff.is_empty() {
                    println!("{:>5.1}s  {}", start.elapsed().as_secs_f32(), diff.join(", "));
                }
            } else {
                println!("start: byte 21 = {:02x}, byte 3 = {:02x}", now[21], now[3]);
            }
            last = Some(now);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    println!("Done.");
    Ok(())
}
