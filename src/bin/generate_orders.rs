use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

use orderbook::Side;

const DEFAULT_OUTPUT: &str = "data/orders_5m.csv";
const ORDER_COUNT: u64 = 5_000_000;
const START_PRICE: u64 = 10_000;
const PRICE_BAND: i64 = 500;
const MAX_PRICE_STEP: i64 = 5;
const MAX_QUANTITY: u64 = 256;

fn main() -> io::Result<()> {
    let output = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_OUTPUT));

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let file = File::create(&output)?;
    let mut writer = BufWriter::new(file);

    let mut price = START_PRICE as i64;
    let mut seed: u64 = 0xfeed_cafe_dead_beef;

    const PRICE_MIN: i64 = START_PRICE as i64 - PRICE_BAND;
    const PRICE_MAX: i64 = START_PRICE as i64 + PRICE_BAND;

    for i in 0..ORDER_COUNT {
        // Alternate sides for repeatable, balanced flow.
        let side = if i % 2 == 0 { Side::Buy } else { Side::Sell };

        if i != 0 {
            seed = lcg(seed);
            let step = bounded_step(seed, MAX_PRICE_STEP);
            price = (price + step).clamp(PRICE_MIN, PRICE_MAX);
        }

        seed = lcg(seed);
        let quantity = 1 + (seed >> 32) % MAX_QUANTITY;
        let side_char = match side {
            Side::Buy => 'B',
            Side::Sell => 'S',
        };
        writeln!(writer, "{},{},{},{}", i, side_char, price as u64, quantity)?;
    }

    writer.flush()?;
    println!("Generated {} orders at {}", ORDER_COUNT, output.display());

    Ok(())
}

#[inline]
fn lcg(mut state: u64) -> u64 {
    // Cheap deterministic noise (Numerical Recipes LCG parameters)
    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
    state
}

#[inline]
fn bounded_step(seed: u64, max_step: i64) -> i64 {
    let span = (2 * max_step + 1) as u64;
    let offset = ((seed >> 32) % span) as i64;
    offset - max_step
}
