use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

use ahash::AHashMap as HashMap;
use thunderdome::{Arena, Index as ArenaIdx};

use crate::{Order, Side, Trade};

#[derive(Debug)]
struct Level {
    price: u64,
    agg_qty: u64,
    queue: VecDeque<ArenaIdx>, // FIFO at this price
    in_heap: bool,             // exactly one heap node per active level
}

#[derive(Clone, Copy, Debug)]
struct BidLevelEntry {
    price: u64,
    lvl: ArenaIdx,
}
impl Eq for BidLevelEntry {}
impl PartialEq for BidLevelEntry {
    fn eq(&self, other: &Self) -> bool {
        self.price == other.price && self.lvl == other.lvl
    }
}
impl Ord for BidLevelEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.price
            .cmp(&other.price)
            .then_with(|| self.lvl.slot().cmp(&other.lvl.slot()))
    }
}
impl PartialOrd for BidLevelEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, Debug)]
struct AskLevelEntry {
    price: u64,
    lvl: ArenaIdx,
}
impl Eq for AskLevelEntry {}
impl PartialEq for AskLevelEntry {
    fn eq(&self, other: &Self) -> bool {
        self.price == other.price && self.lvl == other.lvl
    }
}
impl Ord for AskLevelEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .price
            .cmp(&self.price)
            .then_with(|| self.lvl.slot().cmp(&other.lvl.slot()))
    }
}
impl PartialOrd for AskLevelEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Default)]
pub struct Book {
    orders: Arena<Order>,

    bid_levels: Arena<Level>,
    bid_map: HashMap<u64, ArenaIdx>,
    bid_heap: BinaryHeap<BidLevelEntry>,

    ask_levels: Arena<Level>,
    ask_map: HashMap<u64, ArenaIdx>,
    ask_heap: BinaryHeap<AskLevelEntry>,
}

impl Book {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn place_order(&mut self, mut order: Order) -> Vec<Trade> {
        let mut trades = Vec::new();

        match order.side {
            Side::Buy => {
                // Cross the spread while best ask <= bid price
                while order.quantity > 0 {
                    self.clean_top_asks();
                    let Some(best) = self.ask_heap.peek().copied() else {
                        break;
                    };
                    if best.price > order.price {
                        break;
                    }

                    let _ = self.ask_heap.pop();
                    let lvl_idx = best.lvl;

                    // Mutate best ask level; record remaining qty before dropping the borrow
                    let remaining_after;
                    {
                        let lvl = self.ask_levels.get_mut(lvl_idx).unwrap();
                        lvl.in_heap = false;

                        while order.quantity > 0 && lvl.agg_qty > 0 {
                            let front_idx = *lvl.queue.front().unwrap();
                            let maker = self.orders.get_mut(front_idx).unwrap();
                            debug_assert_eq!(maker.price, lvl.price);

                            let trade_qty = order.quantity.min(maker.quantity);
                            maker.quantity -= trade_qty;
                            order.quantity -= trade_qty;
                            lvl.agg_qty -= trade_qty;

                            trades.push(Trade {
                                maker_id: maker.id,
                                taker_id: order.id,
                                price: maker.price,
                                quantity: trade_qty,
                            });

                            if maker.quantity == 0 {
                                lvl.queue.pop_front();
                                self.orders.remove(front_idx);
                            }
                        }

                        remaining_after = lvl.agg_qty;
                    }

                    if remaining_after > 0 {
                        let lvl = self.ask_levels.get_mut(lvl_idx).unwrap();
                        if !lvl.in_heap {
                            lvl.in_heap = true;
                            self.ask_heap.push(AskLevelEntry {
                                price: lvl.price,
                                lvl: lvl_idx,
                            });
                        }
                    } else {
                        let price_key = best.price;
                        self.ask_map.remove(&price_key);
                        self.ask_levels.remove(lvl_idx);
                    }
                }

                // Residual becomes liquidity
                if order.quantity > 0 {
                    let idx = self.orders.insert(order);
                    let lvl_idx = self.ensure_bid_level(order.price);
                    let lvl = self.bid_levels.get_mut(lvl_idx).unwrap();
                    lvl.queue.push_back(idx);
                    lvl.agg_qty += order.quantity;
                    if !lvl.in_heap {
                        lvl.in_heap = true;
                        self.bid_heap.push(BidLevelEntry {
                            price: lvl.price,
                            lvl: lvl_idx,
                        });
                    }
                }
            }
            Side::Sell => {
                // Cross the spread while best bid >= ask price
                while order.quantity > 0 {
                    self.clean_top_bids();
                    let Some(best) = self.bid_heap.peek().copied() else {
                        break;
                    };
                    if best.price < order.price {
                        break;
                    }

                    let _ = self.bid_heap.pop();
                    let lvl_idx = best.lvl;

                    let remaining_after;
                    {
                        let lvl = self.bid_levels.get_mut(lvl_idx).unwrap();
                        lvl.in_heap = false;

                        while order.quantity > 0 && lvl.agg_qty > 0 {
                            let front_idx = *lvl.queue.front().unwrap();
                            let maker = self.orders.get_mut(front_idx).unwrap();
                            debug_assert_eq!(maker.price, lvl.price);

                            let trade_qty = order.quantity.min(maker.quantity);
                            maker.quantity -= trade_qty;
                            order.quantity -= trade_qty;
                            lvl.agg_qty -= trade_qty;

                            trades.push(Trade {
                                maker_id: maker.id,
                                taker_id: order.id,
                                price: maker.price,
                                quantity: trade_qty,
                            });

                            if maker.quantity == 0 {
                                lvl.queue.pop_front();
                                self.orders.remove(front_idx);
                            }
                        }

                        remaining_after = lvl.agg_qty;
                    }

                    if remaining_after > 0 {
                        let lvl = self.bid_levels.get_mut(lvl_idx).unwrap();
                        if !lvl.in_heap {
                            lvl.in_heap = true;
                            self.bid_heap.push(BidLevelEntry {
                                price: lvl.price,
                                lvl: lvl_idx,
                            });
                        }
                    } else {
                        let price_key = best.price;
                        self.bid_map.remove(&price_key);
                        self.bid_levels.remove(lvl_idx);
                    }
                }

                if order.quantity > 0 {
                    let idx = self.orders.insert(order);
                    let lvl_idx = self.ensure_ask_level(order.price);
                    let lvl = self.ask_levels.get_mut(lvl_idx).unwrap();
                    lvl.queue.push_back(idx);
                    lvl.agg_qty += order.quantity;
                    if !lvl.in_heap {
                        lvl.in_heap = true;
                        self.ask_heap.push(AskLevelEntry {
                            price: lvl.price,
                            lvl: lvl_idx,
                        });
                    }
                }
            }
        }

        trades
    }

    pub fn best_buy(&mut self) -> Option<(u64, u64)> {
        self.clean_top_bids();
        let entry = self.bid_heap.peek().copied()?;
        let lvl = self.bid_levels.get(entry.lvl)?;
        (lvl.agg_qty > 0).then_some((lvl.price, lvl.agg_qty))
    }

    pub fn best_sell(&mut self) -> Option<(u64, u64)> {
        self.clean_top_asks();
        let entry = self.ask_heap.peek().copied()?;
        let lvl = self.ask_levels.get(entry.lvl)?;
        (lvl.agg_qty > 0).then_some((lvl.price, lvl.agg_qty))
    }

    #[inline]
    fn ensure_bid_level(&mut self, price: u64) -> ArenaIdx {
        if let Some(&idx) = self.bid_map.get(&price) {
            return idx;
        }
        let idx = self.bid_levels.insert(Level {
            price,
            agg_qty: 0,
            queue: VecDeque::new(),
            in_heap: false,
        });
        self.bid_map.insert(price, idx);
        idx
    }

    #[inline]
    fn ensure_ask_level(&mut self, price: u64) -> ArenaIdx {
        if let Some(&idx) = self.ask_map.get(&price) {
            return idx;
        }
        let idx = self.ask_levels.insert(Level {
            price,
            agg_qty: 0,
            queue: VecDeque::new(),
            in_heap: false,
        });
        self.ask_map.insert(price, idx);
        idx
    }

    fn clean_top_bids(&mut self) {
        while let Some(entry) = self.bid_heap.peek().copied() {
            let stale = match self.bid_levels.get(entry.lvl) {
                None => true,
                Some(lvl) => !(lvl.in_heap && lvl.agg_qty > 0 && lvl.price == entry.price),
            };
            if stale {
                self.bid_heap.pop();
            } else {
                break;
            }
        }
    }

    fn clean_top_asks(&mut self) {
        while let Some(entry) = self.ask_heap.peek().copied() {
            let stale = match self.ask_levels.get(entry.lvl) {
                None => true,
                Some(lvl) => !(lvl.in_heap && lvl.agg_qty > 0 && lvl.price == entry.price),
            };
            if stale {
                self.ask_heap.pop();
            } else {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Order, OrderId, Side};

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
        let mut book = Book::new();
        let trades = book.place_order(order(B1, Side::Buy, 100, 10));

        assert!(trades.is_empty());
        assert_eq!(book.best_buy(), Some((100, 10)));
        assert!(book.best_sell().is_none());
    }

    #[test]
    fn sell_order_without_existing_bids_adds_to_asks() {
        let mut book = Book::new();
        let trades = book.place_order(order(S1, Side::Sell, 250, 8));

        assert!(trades.is_empty());
        assert_eq!(book.best_sell(), Some((250, 8)));
        assert!(book.best_buy().is_none());
    }

    #[test]
    fn buy_order_matches_single_ask() {
        let mut book = Book::new();
        book.place_order(order(S1, Side::Sell, 100, 5));

        let trades = book.place_order(order(B1, Side::Buy, 125, 5));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.maker_id, S1);
        assert_eq!(trade.taker_id, B1);
        assert_eq!(trade.price, 100);
        assert_eq!(trade.quantity, 5);
        assert!(book.best_sell().is_none());
        assert!(book.best_buy().is_none());
    }

    #[test]
    fn buy_order_partial_fill_requeues_resting_order() {
        let mut book = Book::new();
        book.place_order(order(S1, Side::Sell, 100, 10));

        let trades = book.place_order(order(B1, Side::Buy, 105, 4));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.quantity, 4);
        assert_eq!(trade.price, 100);

        assert_eq!(book.best_sell(), Some((100, 6)));
        let trades_2 = book.place_order(order(B2, Side::Buy, 105, 6));

        assert_eq!(trades_2.len(), 1);
        let trade = &trades_2[0];
        assert_eq!(trade.quantity, 6);
        assert_eq!(trade.price, 100);
        assert_eq!(trade.maker_id, S1);
        assert!(book.best_sell().is_none());
        assert!(book.best_buy().is_none());
    }

    #[test]
    fn buy_order_consumes_multiple_ask_levels() {
        let mut book = Book::new();
        book.place_order(order(S1, Side::Sell, 100, 3));
        book.place_order(order(S2, Side::Sell, 105, 4));

        let trades = book.place_order(order(B1, Side::Buy, 110, 5));

        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0].price, 100);
        assert_eq!(trades[0].quantity, 3);
        assert_eq!(trades[1].price, 105);
        assert_eq!(trades[1].quantity, 2);

        assert_eq!(book.best_sell(), Some((105, 2)));
        let trades_2 = book.place_order(order(B2, Side::Buy, 110, 2));

        assert_eq!(trades_2.len(), 1);
        assert_eq!(trades_2[0].maker_id, S2);
        assert_eq!(trades_2[0].price, 105);
        assert_eq!(trades_2[0].quantity, 2);
        assert!(book.best_sell().is_none());
        assert!(book.best_buy().is_none());
    }

    #[test]
    fn sell_order_matches_single_bid() {
        let mut book = Book::new();
        book.place_order(order(B1, Side::Buy, 120, 6));

        let trades = book.place_order(order(S1, Side::Sell, 110, 6));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.maker_id, B1);
        assert_eq!(trade.taker_id, S1);
        assert_eq!(trade.price, 120);
        assert_eq!(trade.quantity, 6);
        assert!(book.best_buy().is_none());
        assert!(book.best_sell().is_none());
    }

    #[test]
    fn sell_order_partial_fill_requeues_resting_bid() {
        let mut book = Book::new();
        book.place_order(order(B1, Side::Buy, 120, 7));

        let trades = book.place_order(order(S1, Side::Sell, 110, 3));

        assert_eq!(trades.len(), 1);
        let trade = &trades[0];
        assert_eq!(trade.quantity, 3);
        assert_eq!(trade.price, 120);

        assert_eq!(book.best_buy(), Some((120, 4)));
        let trades_2 = book.place_order(order(S2, Side::Sell, 110, 4));

        assert_eq!(trades_2.len(), 1);
        let trade = &trades_2[0];
        assert_eq!(trade.quantity, 4);
        assert_eq!(trade.price, 120);
        assert_eq!(trade.maker_id, B1);
        assert!(book.best_buy().is_none());
        assert!(book.best_sell().is_none());
    }

    #[test]
    fn sell_order_consumes_multiple_bid_levels() {
        let mut book = Book::new();
        book.place_order(order(B1, Side::Buy, 120, 2));
        book.place_order(order(B2, Side::Buy, 115, 4));

        let trades = book.place_order(order(S1, Side::Sell, 110, 5));

        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0].price, 120);
        assert_eq!(trades[0].quantity, 2);
        assert_eq!(trades[1].price, 115);
        assert_eq!(trades[1].quantity, 3);

        assert_eq!(book.best_buy(), Some((115, 1)));
        let trades_2 = book.place_order(order(S2, Side::Sell, 110, 1));

        assert_eq!(trades_2.len(), 1);
        assert_eq!(trades_2[0].maker_id, B2);
        assert_eq!(trades_2[0].price, 115);
        assert_eq!(trades_2[0].quantity, 1);
        assert!(book.best_buy().is_none());
        assert!(book.best_sell().is_none());
    }
}
