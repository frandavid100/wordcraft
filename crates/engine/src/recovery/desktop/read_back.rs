//! Reads a snapshot a block at a time, and a table's rows one by one, keeping none: to know that
//! it can be restored, or that it is the document it was made from, without the room a second
//! document takes.

use super::{RecoveryInfo, Snapshot};
use serde::Deserialize;
use serde::de::value::{MapAccessDeserializer, SeqDeserializer};
use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, IntoDeserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;
use std::sync::Arc;
use wordcraft_doc::{Block, Document, Row, Table};

/// What a snapshot says of itself, once its document reads too.
pub(super) struct Header {
    pub version: u32,
    pub info: RecoveryInfo,
    pub generation: u64,
}

/// Reads a snapshot, and fails unless its document is the one given, if any.
pub(super) struct ReadThrough<'a>(pub Option<&'a Snapshot>);

/// A value that has to read, and to be the one given, if any.
struct Reads<'a, T>(Option<&'a T>);

/// A list whose items each read as [`Reads`] does.
struct Items<'a, T>(Option<&'a [T]>);

/// A struct's fields, its list `field` read by `items` and given on as empty.
struct Apart<M, S> {
    map: M,
    field: &'static str,
    items: Option<S>,
    found: bool,
}

fn same<E: Error>(is: bool) -> Result<(), E> {
    if is { Ok(()) } else { Err(E::custom("not the document that was written")) }
}

impl<'de, M: MapAccess<'de>, S: DeserializeSeed<'de>> MapAccess<'de> for Apart<M, S> {
    type Error = M::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, M::Error> {
        let Some(key) = self.map.next_key::<String>()? else { return Ok(None) };
        self.found = key == self.field;
        seed.deserialize(key.into_deserializer()).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, M::Error> {
        if !self.found {
            return self.map.next_value_seed(seed);
        }
        let items = self.items.take().ok_or_else(|| M::Error::duplicate_field(self.field))?;
        self.map.next_value_seed(items)?;
        seed.deserialize(SeqDeserializer::new(std::iter::empty::<()>()))
    }
}

impl<'de, 'a, T> DeserializeSeed<'de> for Items<'a, T>
where
    Reads<'a, T>: DeserializeSeed<'de>,
{
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de, 'a, T> Visitor<'de> for Items<'a, T>
where
    Reads<'a, T>: DeserializeSeed<'de>,
{
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let Some(known) = self.0 else {
            while seq.next_element_seed(Reads(None))?.is_some() {}
            return Ok(());
        };
        for item in known {
            same(seq.next_element_seed(Reads(Some(item)))?.is_some())?;
        }
        same(seq.next_element::<IgnoredAny>()?.is_none())
    }
}

impl<'de> DeserializeSeed<'de> for Reads<'_, Row> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        let row = Row::deserialize(d)?;
        same(self.0.is_none_or(|known| row == *known))
    }
}

impl<'de> DeserializeSeed<'de> for Reads<'_, Arc<Block>> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Reads<'_, Arc<Block>> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a block")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        let table = self.0.and_then(|b| b.as_table());
        // A paragraph has no rows, so nothing of it is left out.
        let read =
            Block::deserialize(MapAccessDeserializer::new(Apart { map, field: "rows", items: Some(Items(table.map(|t| &*t.rows))), found: false }))?;
        same(match (self.0.map(|b| &**b), read) {
            (None, _) => true,
            (Some(Block::Table(known)), Block::Table(read)) => {
                let Table { props, grid, rows: _, controls } = known;
                (props, grid, controls) == (&read.props, &read.grid, &read.controls)
            }
            (Some(known), read) => read == *known,
        })
    }
}

impl<'de> DeserializeSeed<'de> for Reads<'_, Document> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Reads<'_, Document> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a document")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        let rest = Apart { map, field: "body", items: Some(Items(self.0.map(|d| &*d.body))), found: false };
        let rest = Document::deserialize(MapAccessDeserializer::new(rest))?;
        same(self.0.is_none_or(|known| {
            let mut known = known.clone();
            known.body.clear();
            rest == known
        }))
    }
}

impl<'de> DeserializeSeed<'de> for ReadThrough<'_> {
    type Value = Header;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Header, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for ReadThrough<'_> {
    type Value = Header;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a recovery copy")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Header, A::Error> {
        let (mut version, mut info, mut generation, mut document) = (None, None, None, None);
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "version" => version = Some(map.next_value()?),
                "info" => info = Some(map.next_value()?),
                "generation" => generation = Some(map.next_value()?),
                "document" => document = Some(map.next_value_seed(Reads(self.0.map(|s| &s.document)))?),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        document.ok_or_else(|| A::Error::missing_field("document"))?;
        Ok(Header {
            version: version.ok_or_else(|| A::Error::missing_field("version"))?,
            info: info.ok_or_else(|| A::Error::missing_field("info"))?,
            generation: generation.ok_or_else(|| A::Error::missing_field("generation"))?,
        })
    }
}
