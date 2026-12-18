//! Says whether an Ogg file needs the header fix for Android's player, and
//! with an output path writes a fixed copy there (the original is only read).
//!
//! cargo run -p djinn-library --example ogg_header -- song.ogg [fixed.ogg]

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let Some(input) = args.next().map(PathBuf::from) else {
        return Err("usage: ogg_header <song.ogg> [fixed.ogg]".into());
    };
    match djinn_library::ogg::header_patch(&input)? {
        None => println!("needs nothing"),
        Some(patch) => {
            println!(
                "needs a fix: {} bytes from byte {}",
                patch.bytes.len(),
                patch.offset
            );
            if let Some(output) = args.next() {
                let mut data = std::fs::read(&input)?;
                patch.apply(0, &mut data);
                std::fs::write(&output, data)?;
                println!("wrote {output}");
            }
        }
    }
    Ok(())
}
