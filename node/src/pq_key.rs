//! `awarizon-node pq-key`: generate and inspect post-quantum (ML-DSA-65)
//! account keys.

use awarizon_pq::Pair;
use sp_core::crypto::{Ss58AddressFormat, Ss58Codec};

/// Post-quantum account key utilities.
#[derive(Debug, clap::Subcommand)]
pub enum PqKeyCmd {
	/// Generate a new random ML-DSA-65 account key.
	Generate(OutputOpts),
	/// Show the public key and address for a secret seed or dev URI.
	Inspect {
		/// A 32-byte secret seed as hex (`0x…`), or a development URI such
		/// as `//Alice`. Dev URIs are public knowledge: never fund them on a
		/// real network.
		secret: String,
		#[command(flatten)]
		output: OutputOpts,
	},
}

/// Output options shared by the subcommands.
#[derive(Debug, clap::Args)]
pub struct OutputOpts {
	/// SS58 address prefix.
	#[arg(long, default_value_t = 42)]
	pub ss58_prefix: u16,
	/// Also print the full 1952-byte public key as hex.
	#[arg(long)]
	pub full_public: bool,
	/// Print JSON instead of text.
	#[arg(long)]
	pub json: bool,
}

impl PqKeyCmd {
	pub fn run(&self) -> sc_cli::Result<()> {
		match self {
			PqKeyCmd::Generate(output) => print_pair(&Pair::generate(), true, output),
			PqKeyCmd::Inspect { secret, output } => {
				let pair = parse_secret(secret)?;
				print_pair(&pair, true, output)
			},
		}
		Ok(())
	}
}

fn parse_secret(secret: &str) -> sc_cli::Result<Pair> {
	if secret.starts_with("//") {
		return Ok(Pair::from_dev_uri(secret));
	}
	let bytes = hex::decode(secret.trim_start_matches("0x"))
		.map_err(|e| sc_cli::Error::Input(format!("seed is not valid hex: {e}")))?;
	let seed: [u8; 32] = bytes
		.try_into()
		.map_err(|_| sc_cli::Error::Input("seed must be exactly 32 bytes".into()))?;
	Ok(Pair::from_seed(&seed))
}

fn print_pair(pair: &Pair, show_secret: bool, output: &OutputOpts) {
	let account = pair.account_id();
	let address = account.to_ss58check_with_version(Ss58AddressFormat::custom(output.ss58_prefix));
	let account_hex = format!("0x{}", hex::encode(<[u8; 32]>::from(account.clone())));
	let public = pair.public();
	let public_hex = format!("0x{}", hex::encode(public.0));
	let public_short = format!("0x{}…", hex::encode(&public.0[..16]));
	let seed_hex = format!("0x{}", hex::encode(pair.seed()));

	if output.json {
		let mut v = serde_json::json!({
			"scheme": "ML-DSA-65",
			"ss58Address": address,
			"accountId": account_hex,
			"publicKey": if output.full_public { public_hex } else { public_short },
		});
		if show_secret {
			v["secretSeed"] = serde_json::Value::String(seed_hex);
		}
		println!("{}", serde_json::to_string_pretty(&v).expect("json serialization; qed"));
		return;
	}

	println!("Scheme:        ML-DSA-65 (NIST FIPS 204)");
	if show_secret {
		println!("Secret seed:   {seed_hex}");
	}
	println!("Account ID:    {account_hex}");
	println!("SS58 address:  {address}");
	if output.full_public {
		println!("Public key:    {public_hex}");
	} else {
		println!("Public key:    {public_short} (1952 bytes; --full-public to print)");
	}
	if show_secret {
		eprintln!(
			"\nKeep the secret seed safe: anyone who has it controls this account. \
			 It is the only thing needed to recreate the key."
		);
	}
}
