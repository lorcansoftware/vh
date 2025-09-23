use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use criterion::{Criterion, criterion_group, criterion_main};
use orderbook::cool_orderbook::Book as HeapOrderbook;
use orderbook::simple_orderbook::Orderbook as SimpleOrderbook;
use orderbook::{Order, Side};

const DATA_PATH: &str = "data/orders_5m.csv";

fn load_orders(path: &Path) -> Vec<Order> {
    let file = File::open(path).unwrap_or_else(|err| {
        panic!(
            "{}\nGenerate the data file with `cargo run --bin generate_orders [output]`.",
            err
        )
    });
    let reader = BufReader::new(file);

    reader
        .lines()
        .enumerate()
        .map(|(idx, line)| {
            let line = line.expect("failed to read line");
            parse_order_line(&line).unwrap_or_else(|msg| {
                panic!("{} at line {}", msg, idx + 1);
            })
        })
        .collect()
}

fn parse_order_line(line: &str) -> Result<Order, &'static str> {
    let mut parts = line.split(',');
    let id = parts
        .next()
        .ok_or("missing id")?
        .parse::<u64>()
        .map_err(|_| "invalid id")?;
    let side = match parts.next().ok_or("missing side")? {
        "B" => Side::Buy,
        "S" => Side::Sell,
        _ => return Err("invalid side"),
    };
    let price = parts
        .next()
        .ok_or("missing price")?
        .parse::<u64>()
        .map_err(|_| "invalid price")?;
    let quantity = parts
        .next()
        .ok_or("missing quantity")?
        .parse::<u64>()
        .map_err(|_| "invalid quantity")?;
    if parts.next().is_some() {
        return Err("unexpected extra data");
    }
    Ok(Order {
        id,
        side,
        price,
        quantity,
    })
}

fn bench_place_orders(c: &mut Criterion) {
    let orders = load_orders(Path::new(DATA_PATH));

    let mut group = c.benchmark_group("orderbook_place_order_5m");
    group.bench_function("cool", |b| {
        b.iter(|| {
            let mut book = HeapOrderbook::new();
            for order in &orders {
                let _ = book.place_order(*order);
            }
        });
    });
    group.bench_function("simple", |b| {
        b.iter(|| {
            let mut book = SimpleOrderbook::new();
            for order in &orders {
                let _ = book.place_order(*order);
            }
        });
    });

    group.finish();
}

criterion_group!(benches, bench_place_orders);
criterion_main!(benches);
