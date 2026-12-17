//! Dump a device's controls and try an exposure setting:
//! `cargo run -p glass-capture --example controls -- /dev/video1 [auto|locked|<us>]`
use glass_capture::{Exposure, apply_exposure, list_controls};

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "/dev/video1".into());
    let want: Exposure = args
        .next()
        .map(|s| s.parse().expect("exposure"))
        .unwrap_or(Exposure::Locked);
    let dev = v4l::Device::with_path(&path)?;
    let ctls = list_controls(&dev)?;
    println!("{} controls", ctls.len());
    for d in &ctls {
        println!(
            "{:#010x} {:<32} {:?} min {} max {} default {}",
            d.id, d.name, d.typ, d.minimum, d.maximum, d.default
        );
    }
    println!("apply {want:?}: {:?}", apply_exposure(&dev, want, 33_333)?);
    Ok(())
}
