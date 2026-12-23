//! Debug helper: prints DPI stage changes for 20 s. Press the DPI button.
fn main() -> anyhow::Result<()> {
    let ev = dpi_switcher::device::StageEvents::open(dpi_switcher::model::Model::default().usb())?;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < end {
        if let Some(s) = ev.next_stage(std::time::Duration::from_millis(500))? {
            println!("stage {s}");
        }
    }
    Ok(())
}
