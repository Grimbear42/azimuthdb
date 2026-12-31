use crate::error::{Error, Result};

const MAX_KEY_LEN: usize = 4 * 1024;
const MAX_VALUE_LEN: usize = 1024 * 1024;
const CRC_INDEX: usize = 0;
const LENGTH_INDEX: usize = 4;
const TYPE_INDEX: usize = 8;
const KEY_LEN_INDEX: usize = 9;
const KEY_INDEX: usize = 13;

#[derive(Debug, PartialEq)]
/// Internal error type for failures while decoding a record
enum DecodeError {
    /// insufficient bytes, length out of range, or CRC mismatch, may be torn tail
    InvalidRecord,
    /// Good CRC, but type or key_len are invalid.  Always corruption
    BadContents,
}

/// Types of Records within the WAL
#[derive(Debug, Clone, Copy, PartialEq)]
enum RecordType {
    Put = 1,
    Delete = 2,
}

/// Represents a single record in the Write-Ahead Log.
#[derive(Debug, PartialEq)]
struct Record {
    length: u32,
    record_type: RecordType,
    key_len: u32,
    key: Vec<u8>,
    value: Vec<u8>,
}

impl Record {
    fn put(key: Vec<u8>, value: Vec<u8>) -> Result<Self> {
        // validate key size
        if key.is_empty() {
            return Err(Error::EmptyKey);
        }
        if key.len() > MAX_KEY_LEN {
            return Err(Error::KeyTooLarge { len: key.len() });
        }

        // validate value size
        if value.len() > MAX_VALUE_LEN {
            return Err(Error::ValueTooLarge { len: value.len() });
        }

        let key_len = key.len() as u32;
        // 1 byte for the record type, 4 bytes for key_len
        let length = 1 + 4 + key_len + value.len() as u32;

        Ok(Self {
            length,
            record_type: RecordType::Put,
            key_len,
            key,
            value,
        })
    }

    fn delete(key: Vec<u8>) -> Result<Self> {
        // validate key size
        if key.is_empty() {
            return Err(Error::EmptyKey);
        }
        if key.len() > MAX_KEY_LEN {
            return Err(Error::KeyTooLarge { len: key.len() });
        }

        let key_len = key.len() as u32;
        let length = 1 + 4 + key_len;

        Ok(Self {
            length,
            record_type: RecordType::Delete,
            key_len,
            key,
            value: Vec::<u8>::new(),
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut encoding = Vec::new();
        encoding.extend_from_slice(&self.length.to_le_bytes());
        encoding.push(self.record_type as u8);
        encoding.extend_from_slice(&self.key_len.to_le_bytes());
        encoding.extend_from_slice(&self.key);
        encoding.extend_from_slice(&self.value);

        let crc = crc32fast::hash(&encoding);

        encoding.splice(0..0, crc.to_le_bytes());

        encoding
    }

    fn decode(buf: &[u8]) -> std::result::Result<Self, DecodeError> {
        // extract the crc value and the length so we can verify the checksum
        let crc: u32 = read_u32(buf, CRC_INDEX).ok_or(DecodeError::InvalidRecord)?;
        let length: u32 = read_u32(buf, LENGTH_INDEX).ok_or(DecodeError::InvalidRecord)?;

        // calculate the end of the record's location in the buffer
        let value_end: usize = TYPE_INDEX + length as usize;

        let max_len = MAX_KEY_LEN + MAX_VALUE_LEN + 1 + 4;

        // validate length is reasonable and reflects the size of the buffer
        if length < 6 || length as usize > max_len || length as usize > buf.len() - TYPE_INDEX {
            return Err(DecodeError::InvalidRecord);
        }

        // calculate a checksum of the buffer to verify against the crc
        let checksum: u32 = crc32fast::hash(&buf[LENGTH_INDEX..value_end]);

        if crc != checksum {
            return Err(DecodeError::InvalidRecord);
        }

        // extract and validate the record type
        let record_type = match buf[TYPE_INDEX] {
            1 => RecordType::Put,
            2 => RecordType::Delete,
            _ => return Err(DecodeError::BadContents),
        };

        // extract and validate the key length
        let key_len = read_u32(buf, KEY_LEN_INDEX).ok_or(DecodeError::BadContents)?;

        if key_len == 0 || key_len as usize > value_end || key_len as usize > MAX_KEY_LEN {
            return Err(DecodeError::BadContents);
        }

        let value_index = KEY_INDEX + key_len as usize;

        // validate that the value is an appropriate size
        if value_index > value_end || value_end - value_index > MAX_VALUE_LEN {
            return Err(DecodeError::BadContents);
        }

        // extract the key from the buffer
        let key: Vec<u8> = buf
            .get(KEY_INDEX..value_index)
            .ok_or(DecodeError::BadContents)?
            .to_vec();

        // if this is a delete record, there should be no value in the record
        if record_type == RecordType::Delete
            && length as usize != KEY_INDEX - TYPE_INDEX + key_len as usize
        {
            return Err(DecodeError::BadContents);
        } else if record_type == RecordType::Delete {
            return Ok(Self {
                length,
                record_type,
                key_len,
                key,
                value: Vec::<u8>::new(),
            });
        }

        // extract the value from the buffer
        let value: Vec<u8> = buf
            .get(value_index..value_end)
            .ok_or(DecodeError::BadContents)?
            .to_vec();

        // encoded record has passed all checks
        Ok(Self {
            length,
            record_type,
            key_len,
            key,
            value,
        })
    }
}

fn read_u32(buf: &[u8], index: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(index..index + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The limits from the plan, written out here instead of reusing the
    // constants in wal.rs, so a typo in those constants makes a test fail.
    const KEY_LIMIT: usize = 4 * 1024;
    const VALUE_LIMIT: usize = 1024 * 1024;

    // The exact bytes of two small records. The CRCs were calculated outside
    // this crate, so these also catch a CRC taken over the wrong bytes.
    #[rustfmt::skip]
    const PUT_CAT_MEOW: [u8; 20] = [
        0x99, 0xcb, 0x2e, 0x97, // crc
        0x0c, 0x00, 0x00, 0x00, // length = 1 + 4 + 3 + 4 = 12
        0x01,                   // type = put
        0x03, 0x00, 0x00, 0x00, // key_len = 3
        b'c', b'a', b't',
        b'm', b'e', b'o', b'w',
    ];
    #[rustfmt::skip]
    const DELETE_CAT: [u8; 16] = [
        0xcb, 0x37, 0x0b, 0x6f, // crc
        0x08, 0x00, 0x00, 0x00, // length = 1 + 4 + 3 = 8
        0x02,                   // type = delete
        0x03, 0x00, 0x00, 0x00, // key_len = 3
        b'c', b'a', b't',
    ];

    /// Builds record bytes by hand, with a correct `length` and CRC but no
    /// other checks. This lets tests make records that `put` and `delete`
    /// would refuse to create.
    fn raw_record(type_byte: u8, key_len: u32, key: &[u8], value: &[u8]) -> Vec<u8> {
        let length = (1 + 4 + key.len() + value.len()) as u32;

        let mut body = Vec::new();
        body.extend_from_slice(&length.to_le_bytes());
        body.push(type_byte);
        body.extend_from_slice(&key_len.to_le_bytes());
        body.extend_from_slice(key);
        body.extend_from_slice(value);

        let mut out = crc32fast::hash(&body).to_le_bytes().to_vec();
        out.extend_from_slice(&body);
        out
    }

    // ---- put and delete ----

    #[test]
    fn put_sets_every_field() {
        let record = Record::put(b"cat".to_vec(), b"meow".to_vec()).unwrap();

        assert_eq!(record.record_type, RecordType::Put);
        assert_eq!(record.key, b"cat");
        assert_eq!(record.value, b"meow");
        assert_eq!(record.key_len, 3);
        assert_eq!(record.length, 12); // type 1 + key_len 4 + key 3 + value 4
    }

    #[test]
    fn delete_sets_every_field() {
        let record = Record::delete(b"cat".to_vec()).unwrap();

        assert_eq!(record.record_type, RecordType::Delete);
        assert_eq!(record.key, b"cat");
        assert!(record.value.is_empty());
        assert_eq!(record.key_len, 3);
        assert_eq!(record.length, 8); // type 1 + key_len 4 + key 3
    }

    #[test]
    fn empty_keys_are_rejected() {
        let put = Record::put(Vec::new(), b"meow".to_vec());
        assert!(matches!(put, Err(crate::Error::EmptyKey)));

        let delete = Record::delete(Vec::new());
        assert!(matches!(delete, Err(crate::Error::EmptyKey)));
    }

    #[test]
    fn oversized_keys_are_rejected() {
        let key = vec![b'k'; KEY_LIMIT + 1];

        let put = Record::put(key.clone(), Vec::new());
        assert!(matches!(put, Err(crate::Error::KeyTooLarge { len }) if len == KEY_LIMIT + 1));

        let delete = Record::delete(key);
        assert!(matches!(delete, Err(crate::Error::KeyTooLarge { len }) if len == KEY_LIMIT + 1));
    }

    #[test]
    fn oversized_values_are_rejected() {
        let put = Record::put(b"cat".to_vec(), vec![0; VALUE_LIMIT + 1]);
        assert!(matches!(put, Err(crate::Error::ValueTooLarge { len }) if len == VALUE_LIMIT + 1));
    }

    // ---- encode ----

    #[test]
    fn encode_put_matches_the_format() {
        let record = Record::put(b"cat".to_vec(), b"meow".to_vec()).unwrap();
        assert_eq!(record.encode(), PUT_CAT_MEOW);
    }

    #[test]
    fn encode_delete_matches_the_format() {
        let record = Record::delete(b"cat".to_vec()).unwrap();
        assert_eq!(record.encode(), DELETE_CAT);
    }

    // ---- decode, valid records ----

    #[test]
    fn decode_reads_known_bytes() {
        let put = Record::decode(&PUT_CAT_MEOW).unwrap();
        assert_eq!(put, Record::put(b"cat".to_vec(), b"meow".to_vec()).unwrap());

        let delete = Record::decode(&DELETE_CAT).unwrap();
        assert_eq!(delete, Record::delete(b"cat".to_vec()).unwrap());
    }

    #[test]
    fn records_survive_a_round_trip() {
        let records = [
            // Empty values are allowed.
            Record::put(b"cat".to_vec(), Vec::new()).unwrap(),
            // Keys and values are raw bytes, not text.
            Record::put(vec![0x00, 0xff], vec![0xff, 0x00, 0x80]).unwrap(),
            // The smallest and largest records.
            Record::delete(vec![0]).unwrap(),
            Record::put(vec![b'k'; KEY_LIMIT], vec![b'v'; VALUE_LIMIT]).unwrap(),
            Record::delete(vec![b'k'; KEY_LIMIT]).unwrap(),
        ];

        for record in records {
            // assert! instead of assert_eq!, so that a failure doesn't print
            // a megabyte of bytes.
            assert!(
                Record::decode(&record.encode()).as_ref() == Ok(&record),
                "round trip failed for a {:?} with a {}-byte key and a {}-byte value",
                record.record_type,
                record.key.len(),
                record.value.len(),
            );
        }
    }

    #[test]
    fn decode_ignores_bytes_after_the_record() {
        // Replay passes in the rest of the file, not just one record.
        let mut buf = PUT_CAT_MEOW.to_vec();
        buf.extend_from_slice(&DELETE_CAT);

        let first = Record::decode(&buf).unwrap();
        assert_eq!(first.record_type, RecordType::Put);
        assert_eq!(first.value, b"meow");
    }

    // ---- decode, InvalidRecord: may be a torn tail ----

    #[test]
    fn every_truncation_is_an_invalid_record() {
        for len in 0..PUT_CAT_MEOW.len() {
            let result = Record::decode(&PUT_CAT_MEOW[..len]);
            assert_eq!(
                result,
                Err(DecodeError::InvalidRecord),
                "cut to {len} bytes"
            );
        }
    }

    #[test]
    fn every_flipped_bit_is_an_invalid_record() {
        for at in 0..PUT_CAT_MEOW.len() {
            for bit in 0..8 {
                let mut buf = PUT_CAT_MEOW;
                buf[at] ^= 1 << bit; // ^ is XOR, which flips just that bit

                let result = Record::decode(&buf);
                assert_eq!(
                    result,
                    Err(DecodeError::InvalidRecord),
                    "byte {at}, bit {bit}"
                );
            }
        }
    }

    #[test]
    fn length_out_of_range_is_an_invalid_record() {
        // Both records are complete and have a correct CRC, so only the range
        // check on `length` can return InvalidRecord.
        let too_short = raw_record(1, 0, b"", b""); // length = 5, minimum is 6
        assert_eq!(Record::decode(&too_short), Err(DecodeError::InvalidRecord));

        let key = vec![b'k'; KEY_LIMIT];
        let value = vec![b'v'; VALUE_LIMIT + 1];
        let too_long = raw_record(1, KEY_LIMIT as u32, &key, &value); // maximum + 1
        assert_eq!(Record::decode(&too_long), Err(DecodeError::InvalidRecord));
    }

    #[test]
    fn huge_length_does_not_panic() {
        let mut buf = PUT_CAT_MEOW;
        buf[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Record::decode(&buf), Err(DecodeError::InvalidRecord));
    }

    // ---- decode, BadContents: the CRC matches, so always corruption ----

    #[test]
    fn unknown_type_is_bad_contents() {
        for type_byte in [0, 3, 255] {
            let buf = raw_record(type_byte, 3, b"cat", b"meow");
            assert_eq!(
                Record::decode(&buf),
                Err(DecodeError::BadContents),
                "type {type_byte}"
            );
        }
    }

    #[test]
    fn zero_key_len_is_bad_contents() {
        let buf = raw_record(1, 0, b"", b"meow");
        assert_eq!(Record::decode(&buf), Err(DecodeError::BadContents));
    }

    #[test]
    fn key_len_over_the_limit_is_bad_contents() {
        let key = vec![b'k'; KEY_LIMIT + 1];
        let buf = raw_record(1, key.len() as u32, &key, b"");
        assert_eq!(Record::decode(&buf), Err(DecodeError::BadContents));
    }

    #[test]
    fn key_len_past_the_end_of_the_record_is_bad_contents() {
        // The key and value are 7 bytes together, so 8 is one too many.
        for key_len in [8, u32::MAX] {
            let mut buf = raw_record(1, key_len, b"cat", b"meow");
            // More bytes follow, as they would in a real file. The key must
            // not be read from the next record.
            buf.extend_from_slice(&DELETE_CAT);
            assert_eq!(
                Record::decode(&buf),
                Err(DecodeError::BadContents),
                "key_len {key_len}"
            );
        }
    }

    #[test]
    fn value_over_the_limit_is_bad_contents() {
        // `length` is still in range here, because the key is so short.
        let buf = raw_record(1, 1, b"k", &vec![b'v'; VALUE_LIMIT + 1]);
        assert_eq!(Record::decode(&buf), Err(DecodeError::BadContents));
    }

    #[test]
    fn delete_with_a_value_is_bad_contents() {
        let buf = raw_record(2, 3, b"cat", b"meow");
        assert_eq!(Record::decode(&buf), Err(DecodeError::BadContents));
    }
}
