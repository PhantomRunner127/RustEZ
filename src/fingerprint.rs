use serde::ser::{self, Serialize};

#[derive(Debug)]
pub struct Never;

impl std::fmt::Display for Never {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("never")
    }
}

impl std::error::Error for Never {}

impl ser::Error for Never {
    fn custom<T: std::fmt::Display>(_: T) -> Self {
        Never
    }
}

pub struct Hasher(u64);

impl Hasher {
    fn mix(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517cc1b727220a95);
    }
    fn bytes(&mut self, b: &[u8]) {
        self.mix(b.len() as u64);
        let mut chunks = b.chunks_exact(8);
        for c in &mut chunks {
            self.mix(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut t = [0u8; 8];
            t[..rest.len()].copy_from_slice(rest);
            self.mix(u64::from_le_bytes(t));
        }
    }
}

pub fn of<T: Serialize + ?Sized>(v: &T) -> u64 {
    let mut h = Hasher(0x9e3779b97f4a7c15);
    let _ = v.serialize(&mut h);
    h.0
}

type R = Result<(), Never>;

impl<'a> ser::Serializer for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    fn serialize_bool(self, v: bool) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_i16(self, v: i16) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_i32(self, v: i32) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_i64(self, v: i64) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_u16(self, v: u16) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_u32(self, v: u32) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_u64(self, v: u64) -> R {
        self.mix(v);
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> R {
        self.mix(v.to_bits() as u64);
        Ok(())
    }
    fn serialize_f64(self, v: f64) -> R {
        self.mix(v.to_bits());
        Ok(())
    }
    fn serialize_char(self, v: char) -> R {
        self.mix(v as u64);
        Ok(())
    }
    fn serialize_str(self, v: &str) -> R {
        self.bytes(v.as_bytes());
        Ok(())
    }
    fn serialize_bytes(self, v: &[u8]) -> R {
        self.bytes(v);
        Ok(())
    }
    fn serialize_none(self) -> R {
        self.mix(0xA1);
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> R {
        self.mix(0xA2);
        v.serialize(self)
    }
    fn serialize_unit(self) -> R {
        self.mix(0xA3);
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> R {
        self.mix(0xA4);
        Ok(())
    }
    fn serialize_unit_variant(self, _: &'static str, i: u32, _: &'static str) -> R {
        self.mix(0xA5 ^ ((i as u64) << 8));
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, v: &T) -> R {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, i: u32, _: &'static str, v: &T) -> R {
        self.mix(0xA6 ^ ((i as u64) << 8));
        v.serialize(self)
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Self, Never> {
        self.mix(0xA7 ^ ((len.unwrap_or(0) as u64) << 8));
        Ok(self)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self, Never> {
        Ok(self)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Never> {
        Ok(self)
    }
    fn serialize_tuple_variant(self, _: &'static str, i: u32, _: &'static str, _: usize) -> Result<Self, Never> {
        self.mix(0xA8 ^ ((i as u64) << 8));
        Ok(self)
    }
    fn serialize_map(self, len: Option<usize>) -> Result<Self, Never> {
        self.mix(0xA9 ^ ((len.unwrap_or(0) as u64) << 8));
        Ok(self)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Never> {
        Ok(self)
    }
    fn serialize_struct_variant(self, _: &'static str, i: u32, _: &'static str, _: usize) -> Result<Self, Never> {
        self.mix(0xAA ^ ((i as u64) << 8));
        Ok(self)
    }
}

impl<'a> ser::SerializeSeq for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, v: &T) -> R {
        v.serialize(&mut **self)
    }
    fn end(self) -> R {
        self.mix(0xB1);
        Ok(())
    }
}

impl<'a> ser::SerializeTuple for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, v: &T) -> R {
        v.serialize(&mut **self)
    }
    fn end(self) -> R {
        Ok(())
    }
}

impl<'a> ser::SerializeTupleStruct for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, v: &T) -> R {
        v.serialize(&mut **self)
    }
    fn end(self) -> R {
        Ok(())
    }
}

impl<'a> ser::SerializeTupleVariant for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, v: &T) -> R {
        v.serialize(&mut **self)
    }
    fn end(self) -> R {
        Ok(())
    }
}

impl<'a> ser::SerializeMap for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, v: &T) -> R {
        v.serialize(&mut **self)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> R {
        v.serialize(&mut **self)
    }
    fn end(self) -> R {
        self.mix(0xB2);
        Ok(())
    }
}

impl<'a> ser::SerializeStruct for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, v: &T) -> R {
        self.bytes(key.as_bytes());
        v.serialize(&mut **self)
    }
    fn skip_field(&mut self, key: &'static str) -> R {
        self.bytes(key.as_bytes());
        self.mix(0xB3);
        Ok(())
    }
    fn end(self) -> R {
        Ok(())
    }
}

impl<'a> ser::SerializeStructVariant for &'a mut Hasher {
    type Ok = ();
    type Error = Never;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, v: &T) -> R {
        self.bytes(key.as_bytes());
        v.serialize(&mut **self)
    }
    fn end(self) -> R {
        Ok(())
    }
}
