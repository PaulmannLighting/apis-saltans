# Design decisions

## ZCL and ZDP require `alloc`

ZCL and ZDP use collection types that allocate memory to store protocol data. Both crates are
`no_std` and require a global allocator.

## The coordinator requires Tokio

The coordinator uses Tokio for actor tasks, channels, timers, and asynchronous I/O. Supporting
multiple async runtimes would require substantial implementation and maintenance effort to abstract
over those facilities.
