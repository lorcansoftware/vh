# Valhalla Exchange Interview Orderbook

The project is part 1 of the take-home exercise of interview for a role at Valhalla Exchange.

We implement an orderbook (two actually: a basic one and a more advanced one).

Note that I was allowed to use AI for this exercise so I did use it for some things.

## Summary & Outcomes

There are two orderbooks in `simple_orderbook.rs` and an AI generated `cool_orderbook` (I looked at AI code and asked it to do something very specific to test a theory - more follows).

The `simple_orderbook` is simple in the sense that it stores price levels in a `BTreeMap` and every time we add or retrieve the order it inserts the orders there.

The `cool_orderbook` was meant to test two things:

1. If we can put the more active order flow that tends to be highly dense and collected towards the head, we could use a heap data structure for fast operations and then update the head data structures as the spread across the depth shifted.
2. If we put the orders in an `Arena`/`Slab` data structure so we can avoid making large changes on other data structures along the cache lines, perhaps we get better performance?

I'll confess, it would have been a better idea to test those two ideas separately but I wanted to save some time and avoid back-and-forth so I tested those two together.

I tested the performance using `criterion` crate and it appears that our `simple_orderbook` performs at least 10% better consistently. I believe the overhead was simply not worth the benefit here.

I also believe that while we could get small performance benefits (see data-storage ideas section), the latency should be addressed on how this book should be used in the first place.

## Performance Optimizations

As mentioned previously — we want to address performance in two areas: (1) data structure for storing data, and (2) the way the book is used.

### Data Storage

Traditionally, in an L3 Orderbook (i.e, every single order), most changes in orders are aggregated around the current price levels. Therefore using a `BTreeMap`, while great for having ordered map between price level and set of orders on that map, might not be the best data structure for that storage.

Instead, it might be useful to have a sufficiently large ring-buffer with a pointer to the last order price level. We can then maintain a certain depth both left and right of this pointer and upon shifting the pointer we move the orders at the tail end to a slower data structure such as `BTreeMap`. If every tick is densely packed, we might get better performance.

The `cool_orderbook` tried to do that using an ordered heap data structure, but the performance benefits are negligible.

However, this only works for very active and densely packed order flow with low volatility, which is a rare case. So any effort towards tuning this might eventually indicate slower performance than just using a sorted map similar to `cool_orderbook`.

### Usage

So I implemented the specification in terms of what is expected of input and output of the API. But I wouldn't actually do it like that.

Remember that if the function returns a `Vec<Trade>`, it will need to allocate new memory every time. Since the sequence of trades might not be the same every time, the allocated memory might be different each time.
An orderbook grows fairly rapidly and we might be allocating a lot of memory. While one could optimize for these things, we want to avoid sporadic instances of memory allocation. Particularly when it requires expansion of memory with something like `mmap` (see here: https://blog.codingconfessions.com/p/what-makes-system-calls-expensiver).

Instead every time an order comes up, we should instead use the same buffer using `Vec::with_capacity(...)` that we keep and pass a mutable reference to write to the buffer in-place and avoid fresh memory allocation. `simple_orderbook` implements `place_order_into` function to demonstrate this.

Now, when we write Rust code with a single writer, we often tend to use concurrent data structures where there may be contention. We might even want to use parallel processing. But research shows that a multi-threaded process might not be useful here.

I would use `disruptor` crate here with the processor pinned to a single CPU core to get the lowest latency possible when processing orders (see here: https://lmax-exchange.github.io/disruptor/files/Disruptor-1.0.pdf).

`disruptor_demo` target gives a very small demonstration of how this could be done. Although this will need tuning for other real world use cases.

## Running and Testing

For testing: `cargo test`

For benchmarking: `cargo bench`

For generating data (required for benchmarking & running disruptor demo): `cargo run --bin generate_data`

For running disruptor demo: `cargo run --bin disruptor_demo -- <path-to-generated-data>`
