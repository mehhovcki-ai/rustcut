//! 3D .cube lookup tables, red changes fastest. Carry the data in projects and
//! presets so a render never needs to open an external path.
use serde::{Deserialize, Deserializer, Serialize, de};
use std::fmt::{self, Write};
use std::io::Read;
use std::path::Path;

pub const LUT: &str = "lut";
const MAX_SIZE: usize = 65;
const MAX_ROWS: usize = MAX_SIZE * MAX_SIZE * MAX_SIZE;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
type Rgb = [f32; 3];

#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Cube(Data);

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Data {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    size: usize,
    min: Rgb,
    max: Rgb,
    #[serde(deserialize_with = "bounded_rows")]
    rows: Vec<Rgb>,
}

// Two undo states normally share the same Arc. Avoid walking hundreds of thousands
// of triples for every slider movement.
impl PartialEq for Cube {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other) || self.0 == other.0
    }
}

fn bounded_rows<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Rgb>, D::Error> {
    struct Rows;
    impl<'de> de::Visitor<'de> for Rows {
        type Value = Vec<Rgb>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a 3D colour table")
        }
        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<Rgb>, A::Error> {
            let mut rows = vec![];
            while let Some(row) = seq.next_element()? {
                if rows.len() == MAX_ROWS {
                    return Err(de::Error::custom("colour table too large"));
                }
                rows.push(row);
            }
            Ok(rows)
        }
    }
    d.deserialize_seq(Rows)
}

impl<'de> Deserialize<'de> for Cube {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::checked(Data::deserialize(d)?).map_err(de::Error::custom)
    }
}

impl Cube {
    fn checked(mut data: Data) -> Result<Self, String> {
        data.name = data.name.chars().filter(|c| !c.is_control()).take(120).collect();
        if !(2..=MAX_SIZE).contains(&data.size) || data.rows.len() != data.size.pow(3) {
            return Err("The number of colours must match the cube size (2 to 65)".into());
        }
        if !data.rows.iter().chain([&data.min, &data.max]).flatten().all(|v| v.is_finite() && v.abs() <= 65504.0) {
            return Err("The colour table contains an invalid number".into());
        }
        if (0..3).any(|i| data.max[i] - data.min[i] < 1e-6) {
            return Err("The input range of the colour table must increase".into());
        }
        Ok(Cube(data))
    }

    pub fn new(size: usize, rows: Vec<Rgb>) -> Result<Self, String> {
        Self::checked(Data { name: String::new(), size, min: [0.0; 3], max: [1.0; 3], rows })
    }
    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn size(&self) -> u32 {
        self.0.size as u32
    }
    pub fn domain(&self) -> [Rgb; 2] {
        [self.0.min, self.0.max]
    }
    pub fn rows(&self) -> &[Rgb] {
        &self.0.rows
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| crate::model::plain(&e))?;
        let mut text = String::new();
        let n = file.take(MAX_BYTES + 1).read_to_string(&mut text).map_err(|e| crate::model::plain(&e))?;
        if n as u64 > MAX_BYTES {
            return Err("Choose a .cube file under 16 MiB".into());
        }
        let mut table = Self::parse(&text)?;
        table.0.name = path.file_name().unwrap_or_default().to_string_lossy().chars().filter(|c| !c.is_control()).take(120).collect();
        Ok(table)
    }

    fn parse(text: &str) -> Result<Self, String> {
        let (mut size, mut min, mut max) = (None, None, None);
        let mut rows = vec![];
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with("TITLE ") || line.starts_with("TITLE\t") {
                continue;
            }
            let error = || format!("Invalid 3D colour table at line {}", i + 1);
            let number = |word: &str| word.parse::<f32>().map_err(|_| error());
            let rgb = |a, b, c| -> Result<Rgb, String> { Ok([number(a)?, number(b)?, number(c)?]) };
            let header = rows.is_empty();
            let parts: Vec<_> = line.split_whitespace().take(5).collect();
            match parts.as_slice() {
                ["LUT_3D_SIZE", n] if header && size.is_none() => {
                    let n = n.parse::<usize>().map_err(|_| error())?;
                    if !(2..=MAX_SIZE).contains(&n) {
                        return Err("Choose a 3D colour table with a size from 2 to 65".into());
                    }
                    size = Some(n);
                }
                ["DOMAIN_MIN", a, b, c] if header && min.is_none() => min = Some(rgb(a, b, c)?),
                ["DOMAIN_MAX", a, b, c] if header && max.is_none() => max = Some(rgb(a, b, c)?),
                ["LUT_3D_INPUT_RANGE", a, b] if header && min.is_none() && max.is_none() => {
                    min = Some([number(a)?; 3]);
                    max = Some([number(b)?; 3]);
                }
                ["LUT_1D_SIZE", _] => return Err("Choose a 3D .cube file. This table is one-dimensional.".into()),
                [a, b, c] if size.is_some_and(|n| rows.len() < n.pow(3)) => rows.push(rgb(a, b, c)?),
                _ => return Err(error()),
            }
        }
        let size = size.ok_or("Missing LUT_3D_SIZE")?;
        Self::checked(Data { name: String::new(), size, min: min.unwrap_or([0.0; 3]), max: max.unwrap_or([1.0; 3]), rows })
    }

    pub fn text(&self) -> String {
        let mut out = format!("LUT_3D_SIZE {}\n", self.size());
        for (key, [r, g, b]) in ["DOMAIN_MIN", "DOMAIN_MAX"].into_iter().zip(self.domain()) {
            writeln!(out, "{key} {r} {g} {b}").unwrap();
        }
        for [r, g, b] in self.rows() {
            writeln!(out, "{r} {g} {b}").unwrap();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\u{feff}# test\nTITLE \"A cube\"\nLUT_3D_SIZE 2\nLUT_3D_INPUT_RANGE -1 1\n\
                        0 0 0 # black\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";

    #[test]
    fn lut_files_and_projects_round_trip_with_domain() {
        let lut = Cube::parse(FILE).unwrap();
        assert_eq!(lut.domain(), [[-1.0; 3], [1.0; 3]]);
        assert_eq!(lut.rows()[2], [0.0, 1.0, 0.0]);
        assert_eq!(Cube::parse(&lut.text()).unwrap(), lut);
        let mut data = serde_json::to_value(&lut).unwrap();
        assert_eq!(serde_json::from_value::<Cube>(data.clone()).unwrap(), lut);
        data["size"] = serde_json::json!(4);
        assert!(serde_json::from_value::<Cube>(data).is_err());
    }

    #[test]
    fn lut_refuses_invalid_or_unbounded_tables() {
        for bad in [
            FILE.replace("SIZE 2", "SIZE 1000000000"),
            FILE.replace("SIZE 2", "SIZE 1"),
            FILE.replace("SIZE 2", "SIZE 2\nLUT_3D_SIZE 2"),
            FILE.replace("1 1 1", "NaN 1 1"),
            FILE.replace("1 1 1", "1e90 1 1"),
            FILE.replace("1 1 1", ""),
            FILE.replace("RANGE -1 1", "RANGE 1 1"),
            FILE.replace("3D_SIZE", "1D_SIZE"),
            format!("{FILE}0 0 0"),
        ] {
            assert!(Cube::parse(&bad).is_err(), "{bad}");
        }
    }
}
