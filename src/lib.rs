pub mod cool_orderbook;
pub mod simple_orderbook;

/// People often use Strings for maintaining IDs, but strings are essentially just storing
/// bytes there. If the ID could be limited in the u64 (or a larger integer) value then if we
/// need to copy the value, we could use the direct Copy instead of cloning and fragmenting memory.
pub type OrderId = u64;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Essentially a bid
    Buy = 0,
    /// Essentially an ask
    Sell = 1,
}

#[derive(Debug, Clone, Copy)]
pub struct Order {
    /// ID specific to this order.
    /// Every order is expected to have a different ID
    pub id: OrderId,
    pub side: Side,
    /// We could be using Decimal type from rust_decimal, but calculating
    /// those takes CPU cycles, which is unnecessary here.
    /// 99.99 could be represented as 9999 for example if we were using a representation
    /// with two decimal points of precision (999900) for four points of precision.
    /// It's not strictly important to decide what precision we want to offer the user,
    /// so this book is generic for that decision as long as it fits in a u64.
    /// This representation could be changed to u128 and be rethought otherwise
    /// depending on exact requirements.
    pub price: u64,
    /// Most blockchain assets have a granular precision than a decimal value, but we don't
    /// want to make an assumption on that right now so we treat this similar to how we treat
    /// price for now.
    /// This decision is easy to change at a later stage if we feel differently about this.
    pub quantity: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Trade {
    /// ID of the order providing initial liquidity
    pub maker_id: OrderId,
    /// ID of the order removing existing liquidity
    pub taker_id: OrderId,
    /// See [Order::price] for the datatype guidance
    pub price: u64,
    /// See [Order::quantity] for the datatype guidance
    pub quantity: u64,
}
