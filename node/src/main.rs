//! Awarizon node.
#![warn(missing_docs)]

mod awarizon_rpc;
#[cfg(feature = "runtime-benchmarks")]
mod benchmarking;
mod chain_spec;
mod cli;
mod client;
mod command;
mod pq_key;
mod rpc;
mod service;

fn main() -> sc_cli::Result<()> {
	command::run()
}
