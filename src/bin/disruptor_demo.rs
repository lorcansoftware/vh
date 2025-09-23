use std::error::Error;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::PathBuf;
use std::sync::mpsc;

use disruptor::{self, BusySpin, Producer, Sequence};
use orderbook::simple_orderbook::Orderbook;
use orderbook::{Order, Side, Trade};

const DEFAULT_DATA_PATH: &str = "data/orders_5m.csv";
const RING_BUFFER_SIZE: usize = 1 << 13; // 8192 events; must be a power of two.

#[derive(Clone, Copy)]
struct OrderEvent {
    order: Order,
}

impl Default for OrderEvent {
    fn default() -> Self {
        Self {
            order: Order {
                id: 0,
                side: Side::Buy,
                price: 0,
                quantity: 0,
            },
        }
    }
}

#[derive(Debug)]
struct Summary {
    orders_processed: u64,
    trades_executed: u64,
    total_traded_quantity: u128,
    resting_volume: u128,
    last_trade_price: Option<u64>,
}

struct HandlerState {
    book: Orderbook,
    scratch: Vec<Trade>,
    processed_orders: u64,
    trades_executed: u64,
    traded_quantity: u128,
    resting_volume: i128,
    last_trade_price: Option<u64>,
    summary_tx: Option<mpsc::Sender<Summary>>,
}

impl HandlerState {
    fn new(summary_tx: mpsc::Sender<Summary>) -> Self {
        Self {
            book: Orderbook::new(),
            scratch: Vec::with_capacity(8),
            processed_orders: 0,
            trades_executed: 0,
            traded_quantity: 0,
            resting_volume: 0,
            last_trade_price: None,
            summary_tx: Some(summary_tx),
        }
    }
}

impl Drop for HandlerState {
    fn drop(&mut self) {
        if let Some(tx) = self.summary_tx.take() {
            let summary = Summary {
                orders_processed: self.processed_orders,
                trades_executed: self.trades_executed,
                total_traded_quantity: self.traded_quantity,
                resting_volume: self.resting_volume.max(0) as u128,
                last_trade_price: self.last_trade_price,
            };
            let _ = tx.send(summary);
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let data_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_PATH));

    let file = File::open(&data_path).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "failed to open {}: {err}. Generate it with `cargo run --bin generate_orders {}`",
                data_path.display(),
                data_path.display()
            ),
        )
    })?;

    let reader = BufReader::new(file);
    let (summary_tx, summary_rx) = mpsc::channel();

    let processor =
        |state: &mut HandlerState, event: &OrderEvent, _sequence: Sequence, _eob: bool| {
            state.processed_orders += 1;
            state.scratch.clear();
            state.book.place_order_into(event.order, &mut state.scratch);

            let mut matched: u64 = 0;
            for trade in &state.scratch {
                matched += trade.quantity;
            }
            if let Some(trade) = state.scratch.last() {
                state.last_trade_price = Some(trade.price);
            }

            state.trades_executed += state.scratch.len() as u64;
            state.traded_quantity += u128::from(matched);

            debug_assert!(matched <= event.order.quantity);
            let residual = event.order.quantity.saturating_sub(matched);
            state.resting_volume += i128::from(residual);
            state.resting_volume -= i128::from(matched);
        };

    let state_init = move || HandlerState::new(summary_tx);

    let mut producer =
        disruptor::build_single_producer(RING_BUFFER_SIZE, OrderEvent::default, BusySpin)
            .handle_events_and_state_with(processor, state_init)
            .build();

    for (idx, line) in reader.lines().enumerate() {
        let line = line?;
        let order = parse_order_line(&line).map_err(|msg| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} at line {}", msg, idx + 1),
            )
        })?;

        producer.publish(|event| {
            event.order = order;
        });
    }

    drop(producer);

    let summary = summary_rx.recv().map_err(|err| {
        io::Error::new(
            io::ErrorKind::BrokenPipe,
            format!("failed to receive summary from disruptor consumer: {err}"),
        )
    })?;

    println!(
        "Processed {} orders via Disruptor",
        summary.orders_processed
    );
    println!(
        "Executed {} trades across {} units",
        summary.trades_executed, summary.total_traded_quantity
    );
    println!("Estimated resting volume: {} units", summary.resting_volume);
    match summary.last_trade_price {
        Some(price) => println!("Last trade price observed: {}", price),
        None => println!("No trades were matched"),
    }

    Ok(())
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
