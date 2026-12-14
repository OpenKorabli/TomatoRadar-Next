use std::str;

const MAX_DEPTH: usize = 32;
const MAX_ITEMS: usize = 100_000;
const MAX_STRING_BYTES: usize = 4 * 1024 * 1024;
const MAX_BINARY_BYTES: usize = 8 * 1024 * 1024;

/// Minimal MessagePack value tree used by legacy Lesta arena payloads.
#[derive(Debug)]
pub(crate) enum Value {
    Nil,
    Int(i64),
    UInt(u64),
    Bool,
    Float,
    Str(String),
    Bin(Vec<u8>),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
}

/// Decodes one bounded MessagePack value from the start of `data`.
pub(crate) fn decode(data: &[u8]) -> Result<Value, String> {
    Reader { data, position: 0 }.read(0)
}

struct Reader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.data.len() - self.position
    }

    fn need(&self, count: usize) -> Result<(), String> {
        if count > self.remaining() {
            return Err(format!(
                "MessagePack truncated at byte {} (need {count} bytes, have {})",
                self.position,
                self.remaining()
            ));
        }
        Ok(())
    }

    fn byte(&mut self) -> Result<u8, String> {
        self.need(1)?;
        let byte = self.data[self.position];
        self.position += 1;
        Ok(byte)
    }

    fn bytes(&mut self, count: usize) -> Result<&'a [u8], String> {
        self.need(count)?;
        let bytes = &self.data[self.position..self.position + count];
        self.position += count;
        Ok(bytes)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let bytes = self.bytes(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes = self.bytes(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let bytes = self.bytes(8)?;
        Ok(u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    fn checked_items(&self, count: usize, kind: &str) -> Result<usize, String> {
        if count > MAX_ITEMS {
            return Err(format!(
                "MessagePack {kind} count {count} exceeds the {MAX_ITEMS}-item limit"
            ));
        }
        // Every item needs at least one byte.
        if count > self.remaining() {
            return Err(format!(
                "MessagePack {kind} count {count} exceeds the {} remaining bytes",
                self.remaining()
            ));
        }
        Ok(count)
    }

    fn string(&mut self, count: usize) -> Result<Value, String> {
        if count > MAX_STRING_BYTES {
            return Err(format!(
                "MessagePack string length {count} exceeds the {MAX_STRING_BYTES}-byte limit"
            ));
        }
        let bytes = self.bytes(count)?;
        let text = str::from_utf8(bytes)
            .map_err(|error| format!("MessagePack string is not valid UTF-8: {error}"))?;
        Ok(Value::Str(text.to_owned()))
    }

    fn binary(&mut self, count: usize) -> Result<Value, String> {
        if count > MAX_BINARY_BYTES {
            return Err(format!(
                "MessagePack binary length {count} exceeds the {MAX_BINARY_BYTES}-byte limit"
            ));
        }
        Ok(Value::Bin(self.bytes(count)?.to_vec()))
    }

    fn array(&mut self, count: usize, depth: usize) -> Result<Value, String> {
        let count = self.checked_items(count, "array")?;
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            items.push(self.read(depth + 1)?);
        }
        Ok(Value::Array(items))
    }

    fn map(&mut self, count: usize, depth: usize) -> Result<Value, String> {
        let count = self.checked_items(count, "map")?;
        if count > self.remaining() / 2 {
            return Err(format!(
                "MessagePack map count {count} exceeds the remaining byte budget"
            ));
        }
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let key = self.read(depth + 1)?;
            let value = self.read(depth + 1)?;
            entries.push((key, value));
        }
        Ok(Value::Map(entries))
    }

    fn extension(&mut self, count: usize) -> Result<Value, String> {
        self.byte()?; // Extension type tag; the value is not interpreted.
        self.binary(count)
    }

    fn read(&mut self, depth: usize) -> Result<Value, String> {
        if depth > MAX_DEPTH {
            return Err(format!(
                "MessagePack nesting exceeds the {MAX_DEPTH}-level limit"
            ));
        }
        let marker = self.byte()?;
        match marker {
            0x00..=0x7f => Ok(Value::Int(i64::from(marker))),
            0x80..=0x8f => self.map(usize::from(marker & 0x0f), depth),
            0x90..=0x9f => self.array(usize::from(marker & 0x0f), depth),
            0xa0..=0xbf => self.string(usize::from(marker & 0x1f)),
            0xc0 => Ok(Value::Nil),
            0xc2 | 0xc3 => Ok(Value::Bool),
            0xc4 => {
                let count = usize::from(self.byte()?);
                self.binary(count)
            }
            0xc5 => {
                let count = usize::from(self.u16()?);
                self.binary(count)
            }
            0xc6 => {
                let count = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
                self.binary(count)
            }
            0xc7 => {
                let count = usize::from(self.byte()?);
                self.extension(count)
            }
            0xc8 => {
                let count = usize::from(self.u16()?);
                self.extension(count)
            }
            0xc9 => {
                let count = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
                self.extension(count)
            }
            0xca => {
                self.bytes(4)?;
                Ok(Value::Float)
            }
            0xcb => {
                self.bytes(8)?;
                Ok(Value::Float)
            }
            0xcc => Ok(Value::UInt(u64::from(self.byte()?))),
            0xcd => Ok(Value::UInt(u64::from(self.u16()?))),
            0xce => Ok(Value::UInt(u64::from(self.u32()?))),
            0xcf => Ok(Value::UInt(self.u64()?)),
            0xd0 => Ok(Value::Int(i64::from(self.byte()? as i8))),
            0xd1 => Ok(Value::Int(i64::from(self.u16()? as i16))),
            0xd2 => Ok(Value::Int(i64::from(self.u32()? as i32))),
            0xd3 => Ok(Value::Int(self.u64()? as i64)),
            0xd4..=0xd8 => {
                let count = 1usize << (marker - 0xd4);
                self.extension(count)
            }
            0xd9 => {
                let count = usize::from(self.byte()?);
                self.string(count)
            }
            0xda => {
                let count = usize::from(self.u16()?);
                self.string(count)
            }
            0xdb => {
                let count = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
                self.string(count)
            }
            0xdc => {
                let count = usize::from(self.u16()?);
                self.array(count, depth)
            }
            0xdd => {
                let count = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
                self.array(count, depth)
            }
            0xde => {
                let count = usize::from(self.u16()?);
                self.map(count, depth)
            }
            0xdf => {
                let count = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
                self.map(count, depth)
            }
            0xe0..=0xff => Ok(Value::Int(i64::from(marker as i8))),
            other => Err(format!(
                "MessagePack marker 0x{other:02x} is not supported at byte {}",
                self.position - 1
            )),
        }
    }
}
