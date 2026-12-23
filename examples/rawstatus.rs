//! Debug helper: prints the raw status reply a few times, optionally after a DPI write.
//! cargo run --example rawstatus [dpi...]
use dpi_switcher::device::Receiver;

fn main() -> anyhow::Result<()> {
    let mut rx = Receiver::open(dpi_switcher::model::Model::default().usb())?;
    let stages: Vec<u32> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    println!("before: {}", hex(&rx.raw_status()?));
    if !stages.is_empty() {
        rx.set_dpi_stages(&stages, 1)?;
        println!("wrote {stages:?}");
        // No traffic while the receiver relays the write to the mouse.
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    for i in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        println!("{:>4}ms: {}", (i + 1) * 250, hex(&rx.raw_status()?));
    }
    Ok(())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}
