use std::collections::{BTreeMap, VecDeque};

use crate::{Order, OrderId, Side, Trade};

#[derive(Debug, Default)]
pub struct Orderbook {
    bids: BTreeMap<u64, VecDeque<LevelOrder>>,
    asks: BTreeMap<u64, VecDeque<LevelOrder>>,
}

#[derive(Debug)]
struct LevelOrder {
    id: OrderId,
    quantity: u64,
}

impl Orderbook {
    pub fn new() -> Self {
        Default::default()
    }

    #[inline(always)]
    fn match_buy(&mut self, taker: &mut Order, out: &mut Vec<Trade>) {
        debug_assert_eq!(taker.side, Side::Buy);
        while taker.quantity > 0 {
            let price;
            // single traversal to best ask
            if let Some(mut entry) = self.asks.first_entry() {
                if *entry.key() > taker.price {
                    break;
                }
                price = *entry.key();
                let queue = entry.get_mut();
                while taker.quantity > 0 {
                    if let Some(front) = queue.front_mut() {
                        let qty = if taker.quantity < front.quantity {
                            taker.quantity
                        } else {
                            front.quantity
                        };
                        out.push(Trade {
                            maker_id: front.id,
                            taker_id: taker.id,
                            price,
                            quantity: qty,
                        });
                        front.quantity -= qty;
                        taker.quantity -= qty;
                        if front.quantity == 0 {
                            queue.pop_front();
                        } else {
                            break; // taker fully filled
                        }
                    } else {
                        break; // level emptied
                    }
                }
                if entry.get().is_empty() {
                    entry.remove(); // no re-lookup
                }
            } else {
                break;
            }
        }
    }

    #[inline(always)]
    fn match_sell(&mut self, taker: &mut Order, out: &mut Vec<Trade>) {
        debug_assert_eq!(taker.side, Side::Sell);
        while taker.quantity > 0 {
            let price;
            if let Some(mut entry) = self.bids.last_entry() {
                if *entry.key() < taker.price {
                    break;
                }
                price = *entry.key();
                let queue = entry.get_mut();
                while taker.quantity > 0 {
                    if let Some(front) = queue.front_mut() {
                        let qty = if taker.quantity < front.quantity {
                            taker.quantity
                        } else {
                            front.quantity
                        };
                        out.push(Trade {
                            maker_id: front.id,
                            taker_id: taker.id,
                            price,
                            quantity: qty,
                        });
                        front.quantity -= qty;
                        taker.quantity -= qty;
                        if front.quantity == 0 {
                            queue.pop_front();
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if entry.get().is_empty() {
                    entry.remove();
                }
            } else {
                break;
            }
        }
    }

    #[inline(always)]
    pub fn place_order(&mut self, mut order: Order) -> Vec<Trade> {
        // Small default; caller can reserve bigger via alternate API below
        let mut trades = Vec::with_capacity(4);

        match order.side {
            Side::Buy => self.match_buy(&mut order, &mut trades),
            Side::Sell => self.match_sell(&mut order, &mut trades),
        }

        if order.quantity > 0 {
            let q = LevelOrder {
                id: order.id,
                quantity: order.quantity,
            };
            match order.side {
                Side::Buy => self.bids.entry(order.price).or_default().push_back(q),
                Side::Sell => self.asks.entry(order.price).or_default().push_back(q),
            }
        }
        trades
    }

    #[inline(always)]
    pub fn place_order_into<'a>(&'a mut self, mut order: Order, out: &'a mut Vec<Trade>) {
        // do not clear() here; let the caller reuse capacity across events
        let start_len = out.len();
        match order.side {
            Side::Buy => self.match_buy(&mut order, out),
            Side::Sell => self.match_sell(&mut order, out),
        }
        if order.quantity > 0 {
            let q = LevelOrder {
                id: order.id,
                quantity: order.quantity,
            };
            match order.side {
                Side::Buy => self.bids.entry(order.price).or_default().push_back(q),
                Side::Sell => self.asks.entry(order.price).or_default().push_back(q),
            }
        }
        debug_assert!(out.len() >= start_len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B1: OrderId = 1;
    const B2: OrderId = 2;
    const S1: OrderId = 101;
    const S2: OrderId = 102;

    fn order(id: OrderId, side: Side, price: u64, quantity: u64) -> Order {
        Order {
            id,
            side,
            price,
            quantity,
        }
    }

    #[test]
    fn buy_order_without_existing_asks_adds_to_bids() {
        let mut book = Orderbook::new();
        let trades = book.place_order(order(B1, Side::Buy, 100, 10));

        assert!(trades.is_empty());
        let level = book.bids.get(&100).expect("bid level should exist");
        let resting = level.front().expect("resting order should be queued");
        assert_eq!(resting.id, B1);
        assert_eq!(resting.quantity, 10);
    }

    #[test]
    fn sell_order_without_existing_bids_adds_to_asks() {
        let mut book = Orderbook::new();
        let trades = book.place_order(order(S1, Side::Sell, 250, 8));

        assert!(trades.is_empty());
        let level = book.asks.get(&250).expect("ask level should exist");
        let resting = level.front().expect("resting order should be queued");
        assert_eq!(resting.id, S1);
        assert_eq!(resting.quantity, 8);
    }

    #[test]
    fn buy_order_matches_single_ask() {
        let mut book = Orderbook::new();
        book.place_order(order(S1, Side::Sell, 100, 5));

        let trades = book.place_order(order(B1, Side::Buy, 125, 5));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.maker_id, S1);
        assert_eq!(trade.taker_id, B1);
        assert_eq!(trade.price, 100);
        assert_eq!(trade.quantity, 5);
        assert!(book.asks.is_empty(), "matched ask level should be removed");
        assert!(book.bids.is_empty(), "buy order fully filled");
    }

    #[test]
    fn buy_order_partial_fill_requeues_resting_order() {
        let mut book = Orderbook::new();
        book.place_order(order(S1, Side::Sell, 100, 10));

        let trades = book.place_order(order(B1, Side::Buy, 105, 4));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.quantity, 4);
        assert_eq!(trade.price, 100);

        let level = book.asks.get(&100).expect("remaining ask should persist");
        let resting = level
            .front()
            .expect("resting order should remain at price level");
        assert_eq!(resting.quantity, 6);
        assert_eq!(resting.id, S1);
        assert!(book.bids.is_empty());
    }

    #[test]
    fn buy_order_consumes_multiple_ask_levels() {
        let mut book = Orderbook::new();
        book.place_order(order(S1, Side::Sell, 100, 3));
        book.place_order(order(S2, Side::Sell, 105, 4));

        let trades = book.place_order(order(B1, Side::Buy, 110, 5));

        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0].price, 100);
        assert_eq!(trades[0].quantity, 3);
        assert_eq!(trades[1].price, 105);
        assert_eq!(trades[1].quantity, 2);

        let level = book
            .asks
            .get(&105)
            .expect("second level should hold remainder");
        let resting = level.front().expect("resting order should remain");
        assert_eq!(resting.quantity, 2);
        assert_eq!(resting.id, S2);
        assert!(book.asks.get(&100).is_none());
    }

    #[test]
    fn sell_order_matches_single_bid() {
        let mut book = Orderbook::new();
        book.place_order(order(B1, Side::Buy, 120, 6));

        let trades = book.place_order(order(S1, Side::Sell, 110, 6));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.maker_id, B1);
        assert_eq!(trade.taker_id, S1);
        assert_eq!(trade.price, 120);
        assert_eq!(trade.quantity, 6);
        assert!(book.bids.is_empty(), "matched bid level should be removed");
        assert!(book.asks.is_empty(), "sell order fully filled");
    }

    #[test]
    fn sell_order_partial_fill_requeues_resting_bid() {
        let mut book = Orderbook::new();
        book.place_order(order(B1, Side::Buy, 120, 7));

        let trades = book.place_order(order(S1, Side::Sell, 110, 3));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.quantity, 3);
        assert_eq!(trade.price, 120);

        let level = book.bids.get(&120).expect("remaining bid should persist");
        let resting = level.front().expect("resting order should remain");
        assert_eq!(resting.quantity, 4);
        assert_eq!(resting.id, B1);
        assert!(book.asks.is_empty());
    }

    #[test]
    fn sell_order_consumes_multiple_bid_levels() {
        let mut book = Orderbook::new();
        book.place_order(order(B1, Side::Buy, 120, 2));
        book.place_order(order(B2, Side::Buy, 115, 4));

        let trades = book.place_order(order(S1, Side::Sell, 110, 5));

        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0].price, 120);
        assert_eq!(trades[0].quantity, 2);
        assert_eq!(trades[1].price, 115);
        assert_eq!(trades[1].quantity, 3);

        let level = book
            .bids
            .get(&115)
            .expect("second bid level should hold remainder");
        let resting = level.front().expect("resting order should remain");
        assert_eq!(resting.quantity, 1);
        assert_eq!(resting.id, B2);
        assert!(book.bids.get(&120).is_none());
    }
}
