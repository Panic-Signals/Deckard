//! Verify that the Maschine Mikro MK3 opens over HID and print its device strings,
//! the HID report descriptor summary, and a live event dump.
//!
//! # Usage
//!
//!   cargo run -p deckard-mikro --example mikro-probe
//!
//! Plug in the Mikro MK3 first. On Linux, install the udev rule and re-trigger:
//!
//!   sudo cp scripts/linux/50-deckard-maschine-mikro-mk3.rules /etc/udev/rules.d/
//!   sudo udevadm control --reload && sudo udevadm trigger
//!
//! Press buttons, hit pads, turn the encoder, and touch the strip to see events printed.
//! Ctrl-C to exit.

use deckard_mikro::{Event, Mikro, PRODUCT, VENDOR};

fn main() {
    // ---- 1. Open -----------------------------------------------------------
    let mut mikro = match Mikro::open() {
        Ok(m)  => m,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };

    let (mfr, product) = mikro.device_strings();
    println!(
        "Opened Maschine Mikro MK3  VID {:04x}  PID {:04x}",
        VENDOR, PRODUCT
    );
    println!(
        "  manufacturer : {}",
        mfr.as_deref().unwrap_or("(none)")
    );
    println!(
        "  product      : {}",
        product.as_deref().unwrap_or("(none)")
    );

    // ---- 2. Report descriptor summary (matches jam-hid-reports.rs) ---------
    println!("\nHID report descriptor:");
    {
        let raw = deckard_mikro::open().expect("open for descriptor read");
        let mut buf = [0u8; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        match raw.get_report_descriptor(&mut buf) {
            Ok(n) => {
                use std::collections::BTreeMap;
                let d = &buf[..n];
                println!("  {n} bytes");
                let (mut page, mut id, mut size, mut count) = (0u32, 0u32, 0u32, 0u32);
                let mut usages: Vec<u32> = Vec::new();
                let mut reports: BTreeMap<(&str, u32), Vec<String>> = BTreeMap::new();
                let mut bytes_map: BTreeMap<(&str, u32), u32> = BTreeMap::new();
                let mut i = 0;
                while i < d.len() {
                    let p = d[i];
                    let len = match p & 3 { 3 => 4, x => x as usize };
                    let mut v = 0u32;
                    for k in 0..len {
                        v |= u32::from(*d.get(i + 1 + k).unwrap_or(&0)) << (8 * k);
                    }
                    match p & 0xfc {
                        0x04 => page  = v,
                        0x74 => size  = v,
                        0x94 => count = v,
                        0x84 => id    = v,
                        0x08 => usages.push(v),
                        0x80 | 0x90 | 0xb0 => {
                            let kind = match p & 0xfc {
                                0x80 => "input",
                                0x90 => "output",
                                _    => "feature",
                            };
                            *bytes_map.entry((kind, id)).or_default() += size * count;
                            let list: Vec<String> = usages.iter().map(|u| format!("{u:#x}")).collect();
                            reports
                                .entry((kind, id))
                                .or_default()
                                .push(format!("{count} × {size} bits  page {page:#x}  usages [{}]", list.join(" ")));
                            usages.clear();
                        }
                        _ => {}
                    }
                    i += 1 + len;
                }
                for ((kind, rid), fields) in &reports {
                    println!(
                        "  {kind:<8} {rid:#04x}: {} bytes",
                        bytes_map[&(*kind, *rid)] / 8
                    );
                    for f in fields {
                        println!("    {f}");
                    }
                }
            }
            Err(e) => println!("  (could not read descriptor: {e})"),
        }
    }

    // ---- 3. Live event dump ------------------------------------------------
    println!("\nListening for events (Ctrl-C to exit) …\n");
    let mut events = Vec::new();
    loop {
        events.clear();
        if let Err(e) = mikro.poll(50, &mut events) {
            eprintln!("poll error: {e}");
            break;
        }
        for ev in &events {
            match ev {
                Event::Button(name, true)  => println!("  ▼ {name}"),
                Event::Button(name, false) => println!("  ▲ {name}"),
                Event::EncoderTurn(d)      => println!("  encoder  {:+}", d),
                Event::Strip(0, pos)       => println!("  strip    touch   {:.3}", pos),
                Event::Strip(1, pos)       => println!("  strip    move    {:.3}", pos),
                Event::Strip(2, pos)       => println!("  strip    release {:.3}", pos),
                Event::Strip(_, _)         => {}
                Event::PadOn(pad, p)       => println!("  pad {:2}   on       p={:.4}", pad, p),
                Event::PadPressure(pad, p) => println!("  pad {:2}   pressure p={:.4}", pad, p),
                Event::PadOff(pad)         => println!("  pad {:2}   off", pad),
            }
        }
    }
}
