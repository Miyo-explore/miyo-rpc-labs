//! Hand-rolled base64 and minimal XDR reading for ledger-key
//! construction and contract-instance parsing.
//!
//! The crate has no base64/XDR dependency; the only base64 values the
//! tool handles are XDR ledger keys / entry values, and the `contractTtl`
//! check only needs to walk one known struct shape.

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encode bytes as standard base64 (with `=` padding).
///
/// Implemented by hand: the crate has no base64 dependency, and the only
/// base64 values the tool handles are XDR ledger keys / entry values.
pub(crate) fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(BASE64_ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(BASE64_ALPHABET[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            BASE64_ALPHABET[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            BASE64_ALPHABET[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Decode standard base64 (with or without `=` padding) into bytes.
///
/// Returns `None` on any character outside the alphabet, on bad padding,
/// or on a non-canonical trailing bit pattern.
pub(crate) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let mut padding = 0usize;
    for c in input.bytes() {
        if c == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return None; // data after padding
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    if padding > 2 || bits >= 6 || (bits > 0 && (acc & ((1u32 << bits) - 1)) != 0) {
        return None;
    }
    Some(out)
}

/// A minimal big-endian XDR reader: the `contractTtl` check only needs to
/// walk one known struct shape, not a general XDR decoder.
struct XdrReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> XdrReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn read_i32(&mut self) -> Option<i32> {
        let b = self.bytes.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(i32::from_be_bytes(b.try_into().ok()?))
    }

    fn read_bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let b = self.bytes.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(b)
    }
}

/// What a contract instance entry's executable is.
///
/// The `ContractCode` entry only exists for Wasm executables: a Stellar
/// Asset Contract (or an external reference) has no Wasm hash and
/// therefore no code entry to check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstanceExecutable {
    /// Wasm code: the 32-byte hash identifies the `ContractCode` entry.
    Wasm([u8; 32]),
    /// Stellar Asset Contract: no Wasm, no `ContractCode` entry exists.
    StellarAsset,
    /// External reference: no retrievable `ContractCode` entry.
    ExternalRef,
}

/// Build the base64 XDR `LedgerKey` for a contract's instance entry:
/// `ContractData` (discriminant 6) for the contract address, with the
/// `LedgerKeyContractInstance` key (SCVal discriminant 20) and
/// `PERSISTENT` durability.
///
/// Verified live 2026-11-27 against soroban-testnet.stellar.org: the RPC
/// echoes this exact key back for the contract's instance entry.
pub fn contract_instance_ledger_key(contract_id: &[u8; 32]) -> String {
    let mut xdr = Vec::with_capacity(48);
    xdr.extend_from_slice(&6i32.to_be_bytes()); // LedgerEntryType CONTRACT_DATA
    xdr.extend_from_slice(&1i32.to_be_bytes()); // SCAddress CONTRACT
    xdr.extend_from_slice(contract_id);
    xdr.extend_from_slice(&20i32.to_be_bytes()); // SCVal LEDGER_KEY_CONTRACT_INSTANCE
    xdr.extend_from_slice(&1i32.to_be_bytes()); // ContractDataDurability PERSISTENT
    base64_encode(&xdr)
}

/// Build the base64 XDR `LedgerKey` for a contract's code entry:
/// `ContractCode` (discriminant 7) for the Wasm hash.
pub fn contract_code_ledger_key(wasm_hash: &[u8; 32]) -> String {
    let mut xdr = Vec::with_capacity(36);
    xdr.extend_from_slice(&7i32.to_be_bytes()); // LedgerEntryType CONTRACT_CODE
    xdr.extend_from_slice(wasm_hash);
    base64_encode(&xdr)
}

/// Parse the executable out of a contract instance entry's `xdr` value
/// (base64-encoded `LedgerEntryData`).
///
/// Layout (verified live 2026-11-27 and against the Stellar XDR spec):
/// `LedgerEntryData` discriminant 6 (`CONTRACT_DATA`), `ContractDataEntry`
/// `ext` (ExtensionPoint, 0 = empty), `SCAddress` discriminant 1
/// (`CONTRACT`) + 32-byte contract ID, `SCVal` discriminant 20
/// (`LEDGER_KEY_CONTRACT_INSTANCE`), durability, `SCVal` discriminant 19
/// (`CONTRACT_INSTANCE`), then the `ContractExecutable` discriminant:
/// 0 = WASM (followed by the 32-byte Wasm hash), 1 = STELLAR_ASSET,
/// 2 = EXTERNAL_REF. Returns `None` when the bytes do not parse as a
/// contract instance entry.
pub(crate) fn parse_instance_executable(entry_xdr_b64: &str) -> Option<InstanceExecutable> {
    let bytes = base64_decode(entry_xdr_b64)?;
    let mut r = XdrReader::new(&bytes);
    if r.read_i32()? != 6 {
        return None; // not a CONTRACT_DATA entry
    }
    if r.read_i32()? != 0 {
        return None; // non-empty ExtensionPoint
    }
    if r.read_i32()? != 1 {
        return None; // not a CONTRACT SCAddress
    }
    r.read_bytes(32)?; // contract ID
    if r.read_i32()? != 20 {
        return None; // not a LEDGER_KEY_CONTRACT_INSTANCE key
    }
    let _durability = r.read_i32()?;
    if r.read_i32()? != 19 {
        return None; // not a CONTRACT_INSTANCE value
    }
    match r.read_i32()? {
        0 => {
            let hash = r.read_bytes(32)?;
            let mut wasm_hash = [0u8; 32];
            wasm_hash.copy_from_slice(hash);
            Some(InstanceExecutable::Wasm(wasm_hash))
        }
        1 => Some(InstanceExecutable::StellarAsset),
        2 => Some(InstanceExecutable::ExternalRef),
        _ => None,
    }
}
