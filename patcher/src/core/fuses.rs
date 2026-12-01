use std::{error::Error, fmt};

const SENTINEL: &[u8; 32] = b"dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX";
const REQUIRED_FUSES: [usize; 2] = [4, 5];

#[derive(Debug, PartialEq, Eq)]
pub enum FuseError {
    MissingSentinel,
    TruncatedHeader {
        offset: usize,
    },
    UnsupportedVersion {
        offset: usize,
        version: u8,
    },
    WireTooShort {
        offset: usize,
        length: usize,
    },
    TruncatedWire {
        offset: usize,
        length: usize,
        available: usize,
    },
    RemovedFuse {
        offset: usize,
        index: usize,
    },
    InvalidFuseState {
        offset: usize,
        index: usize,
        state: u8,
    },
}

impl fmt::Display for FuseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::MissingSentinel => f.write_str("Electron fuse sentinel is missing"),
            Self::TruncatedHeader { offset } => {
                write!(f, "Electron fuse header at byte {offset} is truncated")
            }
            Self::UnsupportedVersion { offset, version } => {
                write!(
                    f,
                    "unsupported Electron fuse version {version} at byte {offset}"
                )
            }
            Self::WireTooShort { offset, length } => {
                write!(
                    f,
                    "Electron fuse wire at byte {offset} has {length} entries and needs at least 6"
                )
            }
            Self::TruncatedWire {
                offset,
                length,
                available,
            } => write!(
                f,
                "Electron fuse wire at byte {offset} declares {length} entries but has {available}"
            ),
            Self::RemovedFuse { offset, index } => {
                write!(
                    f,
                    "required Electron fuse {index} at byte {offset} was removed"
                )
            }
            Self::InvalidFuseState {
                offset,
                index,
                state,
            } => write!(
                f,
                "Electron fuse {index} in the wire at byte {offset} has invalid state 0x{state:02x}"
            ),
        }
    }
}

impl Error for FuseError {}

fn sentinel_offsets(binary: &[u8]) -> impl Iterator<Item = usize> + '_ {
    binary
        .windows(SENTINEL.len())
        .enumerate()
        .filter_map(|(offset, bytes)| (bytes == SENTINEL).then_some(offset))
}

pub(crate) fn has_fuse_sentinel(binary: &[u8]) -> bool {
    sentinel_offsets(binary).next().is_some()
}

/// Disables Electron V1's ASAR integrity and ASAR-only loading fuses in every wire.
///
/// Returns whether any byte changed. A malformed wire leaves the entire binary unchanged.
pub fn disable_asar_fuses(binary: &mut [u8]) -> Result<bool, FuseError> {
    let mut wire_starts = Vec::new();
    for offset in sentinel_offsets(binary) {
        let after_sentinel = &binary[offset + SENTINEL.len()..];
        let [version, length, wire @ ..] = after_sentinel else {
            return Err(FuseError::TruncatedHeader { offset });
        };
        if *version != 1 {
            return Err(FuseError::UnsupportedVersion {
                offset,
                version: *version,
            });
        }
        let length = usize::from(*length);
        if length <= REQUIRED_FUSES[1] {
            return Err(FuseError::WireTooShort { offset, length });
        }
        let wire = wire.get(..length).ok_or(FuseError::TruncatedWire {
            offset,
            length,
            available: wire.len(),
        })?;
        for (index, &state) in wire.iter().enumerate() {
            match state {
                b'r' if REQUIRED_FUSES.contains(&index) => {
                    return Err(FuseError::RemovedFuse { offset, index });
                }
                b'0' | b'1' | b'r' => {}
                _ => {
                    return Err(FuseError::InvalidFuseState {
                        offset,
                        index,
                        state,
                    });
                }
            }
        }
        wire_starts.push(offset + SENTINEL.len() + 2);
    }
    if wire_starts.is_empty() {
        return Err(FuseError::MissingSentinel);
    }

    let mut changed = false;
    for start in wire_starts {
        for index in REQUIRED_FUSES {
            let state = &mut binary[start + index];
            changed |= *state != b'0';
            *state = b'0';
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::{FuseError, disable_asar_fuses};

    fn wire(version: u8, states: &[u8]) -> Vec<u8> {
        let mut bytes = b"dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX".to_vec();
        bytes.extend([version, u8::try_from(states.len()).unwrap()]);
        bytes.extend(states);
        bytes
    }

    #[test]
    fn disables_only_the_required_fuses() {
        let mut bytes = [b"header\x00".as_slice(), &wire(1, b"010r1110")].concat();

        assert_eq!(disable_asar_fuses(&mut bytes), Ok(true));
        assert_eq!(
            bytes,
            [b"header\x00".as_slice(), &wire(1, b"010r0010")].concat()
        );
    }

    #[test]
    fn disables_both_wires_in_a_universal_binary() {
        let inter_slice_bytes = b"\0\xFF\x00";
        let mut bytes = [
            wire(1, b"000011").as_slice(),
            inter_slice_bytes,
            &wire(1, b"111110r"),
        ]
        .concat();

        assert_eq!(disable_asar_fuses(&mut bytes), Ok(true));
        assert_eq!(
            bytes,
            [
                wire(1, b"000000").as_slice(),
                inter_slice_bytes,
                &wire(1, b"111100r"),
            ]
            .concat()
        );
    }

    #[test]
    fn already_disabled_fuses_are_a_no_op() {
        let mut bytes = wire(1, b"110100");
        let original = bytes.clone();

        assert_eq!(disable_asar_fuses(&mut bytes), Ok(false));
        assert_eq!(bytes, original);
    }

    #[test]
    fn reports_a_missing_sentinel() {
        assert_eq!(
            disable_asar_fuses(&mut [0; 64]),
            Err(FuseError::MissingSentinel)
        );
    }

    #[test]
    fn rejects_unsupported_version() {
        assert_eq!(
            disable_asar_fuses(&mut wire(2, b"000011")),
            Err(FuseError::UnsupportedVersion {
                offset: 0,
                version: 2,
            })
        );
    }

    #[test]
    fn rejects_each_removed_required_fuse() {
        for (index, states) in [(4, b"0000r1"), (5, b"00001r")] {
            assert_eq!(
                disable_asar_fuses(&mut wire(1, states)),
                Err(FuseError::RemovedFuse { offset: 0, index })
            );
        }
    }

    #[test]
    fn rejects_a_truncated_header() {
        let mut bytes = b"dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX\x01".to_vec();

        assert_eq!(
            disable_asar_fuses(&mut bytes),
            Err(FuseError::TruncatedHeader { offset: 0 })
        );
    }

    #[test]
    fn rejects_a_wire_without_both_required_fuses() {
        assert_eq!(
            disable_asar_fuses(&mut wire(1, b"00001")),
            Err(FuseError::WireTooShort {
                offset: 0,
                length: 5,
            })
        );
    }

    #[test]
    fn rejects_a_wire_shorter_than_its_declared_length() {
        let mut bytes = wire(1, b"000011");
        bytes.pop();

        assert_eq!(
            disable_asar_fuses(&mut bytes),
            Err(FuseError::TruncatedWire {
                offset: 0,
                length: 6,
                available: 5,
            })
        );
    }

    #[test]
    fn malformed_second_wire_leaves_first_wire_unchanged() {
        let first = wire(1, b"000011");
        let mut bytes = [first.as_slice(), &wire(1, b"00001X")].concat();
        let original = bytes.clone();

        assert_eq!(
            disable_asar_fuses(&mut bytes),
            Err(FuseError::InvalidFuseState {
                offset: first.len(),
                index: 5,
                state: b'X',
            })
        );
        assert_eq!(bytes, original);
    }
}
