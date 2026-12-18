//! Named live parameters of each block (FM3), with display units and ranges.
//!
//! Ids are the live parameter ids that [`crate::protocol::set_param_raw`] and
//! [`crate::protocol::read_block`] use. Names come from FM3-Edit's catalog.
//! Units, ranges and curves were measured on an FM3 (firmware 12) for most
//! continuous parameters (`measured`), from the display text the unit returns
//! for each set; the others are the catalog's display conventions. A value maps
//! to raw values linearly, or logarithmically where `log` is set, over the range.

mod table {
    include!("param_table.rs");
}

/// How a parameter is shown on the unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(rename_all = "snake_case")
)]
pub enum Unit {
    /// A list (types, modes): the value is an ordinal.
    Enum,
    /// A whole number (voices, taps): the value is an ordinal.
    Count,
    Knob10,
    Knob20,
    Db,
    Ms,
    Seconds,
    Hz,
    Percent,
    BipolarPercent,
    Semitones,
    Degrees,
    Ratio,
    Picofarad,
    Cents,
    Centimeters,
    Meters,
    /// A number without a unit.
    Plain,
    /// Continuous, range unknown: raw values only.
    Numeric,
    /// Not identified yet: raw values only.
    Unverified,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Param {
    /// Live parameter id.
    pub id: u16,
    /// FM3-Edit's symbol, e.g. `DELAY_TIME`.
    pub symbol: &'static str,
    /// The editor's caption, e.g. `Time`, or one made from the symbol.
    pub name: &'static str,
    /// `name` is the editor's caption.
    pub caption: bool,
    pub unit: Unit,
    pub min: Option<f32>,
    pub max: Option<f32>,
    /// The range maps to raw values logarithmically.
    pub log: bool,
    /// Unit, range and curve were measured on an FM3, not taken from the catalog.
    pub measured: bool,
    /// The unit shows whole steps, cutting the value toward zero.
    pub stepped: bool,
    /// Option names of a list, by ordinal, as the unit shows them (empty when
    /// not read; type lists are named by [`crate::body::type_name`]).
    pub options: &'static [&'static str],
}

/// An f32 range bound as the decimal it was written as (0.1, not 0.10000000149).
fn widen(x: f32) -> f64 {
    format!("{x}").parse().unwrap_or(x as f64)
}

/// Largest raw value of a continuous parameter.
pub const RAW_MAX: u16 = 65534;

impl Param {
    /// A list or count: set with an ordinal, not a raw value.
    pub fn is_discrete(&self) -> bool {
        matches!(self.unit, Unit::Enum | Unit::Count)
    }

    /// The display range, when the value converts to and from raw values.
    pub fn range(&self) -> Option<(f64, f64)> {
        match (self.min, self.max) {
            (Some(lo), Some(hi)) if hi > lo && !self.is_discrete() => Some((widen(lo), widen(hi))),
            _ => None,
        }
    }

    /// The block's type list (`<FAMILY>_TYPE`), whose ordinals are type ids.
    pub fn is_type(&self) -> bool {
        self.symbol
            .split_once('_')
            .is_some_and(|(_, rest)| rest == "TYPE")
    }

    /// Name of a list ordinal: a type name for the block's type, else an option.
    pub fn ordinal_name(&self, block: &str, ordinal: u16) -> Option<&'static str> {
        if self.is_type() {
            crate::body::type_name(family(block), ordinal)
        } else {
            self.options.get(ordinal as usize).copied()
        }
    }

    /// Ordinal of a list option or type name: an exact match (case ignored),
    /// else a unique partial one.
    pub fn find_ordinal(&self, block: &str, name: &str) -> Result<u16, String> {
        if self.is_type() {
            return crate::body::find_type(family(block), name);
        }
        if self.options.is_empty() {
            return Err(format!("{} takes a number", self.symbol));
        }
        let q = name.trim().to_lowercase();
        let pos = |f: &dyn Fn(&str) -> bool| -> Vec<usize> {
            (0..self.options.len())
                .filter(|&i| f(&self.options[i].to_lowercase()))
                .collect()
        };
        let exact = pos(&|o| o == q);
        let found = if exact.is_empty() {
            pos(&|o| o.contains(&q))
        } else {
            exact
        };
        match found.as_slice() {
            [i] => Ok(*i as u16),
            [] => Err(format!(
                "{}: no option {name:?}; options: {}",
                self.symbol,
                self.options.join(", ")
            )),
            many => Err(format!(
                "{}: {name:?} matches {}",
                self.symbol,
                many.iter()
                    .map(|&i| self.options[i])
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// Raw value (0..=65534) of a display value.
    pub fn to_raw(&self, value: f64) -> Result<u16, String> {
        let (lo, hi) = self.range().ok_or_else(|| {
            format!(
                "{} has no known display range; give a raw value",
                self.symbol
            )
        })?;
        if !(lo..=hi).contains(&value) {
            return Err(format!(
                "{} must be within {lo}..{hi}, got {value}",
                self.symbol
            ));
        }
        // A stepped value aims at the middle of its step, away from zero.
        let value = if self.stepped && value != 0.0 {
            (value.round() + 0.5 * value.signum()).clamp(lo, hi)
        } else {
            value
        };
        let t = if self.log && lo > 0.0 {
            (value.ln() - lo.ln()) / (hi.ln() - lo.ln())
        } else {
            (value - lo) / (hi - lo)
        };
        Ok((t * RAW_MAX as f64).round() as u16)
    }

    /// Display value of a raw value.
    pub fn display(&self, raw: u16) -> Option<f64> {
        let (lo, hi) = self.range()?;
        let t = raw.min(RAW_MAX) as f64 / RAW_MAX as f64;
        Some(if self.log && lo > 0.0 {
            (lo.ln() + t * (hi.ln() - lo.ln())).exp()
        } else {
            lo + t * (hi - lo)
        })
    }
}

/// Block family of a block name with an optional instance number ("Delay2" -> "Delay").
fn family(block: &str) -> &str {
    block.trim_end_matches(|c: char| c.is_ascii_digit())
}

/// The live parameters of a block family, sorted by id; empty when unknown.
pub fn block_params(block: &str) -> &'static [Param] {
    let family = family(block);
    table::BLOCKS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(family))
        .map_or(&[], |(_, params)| *params)
}

/// Block families that have a parameter table.
pub fn blocks() -> impl Iterator<Item = &'static str> {
    table::BLOCKS.iter().map(|(name, _)| *name)
}

/// Finds a parameter by id, symbol (with or without the family prefix), or
/// caption, case ignored; else by a unique part of a caption or symbol.
/// A caption shared by several parameters picks the lowest id: the main knob
/// comes first, then meters and advanced copies.
pub fn find_param(block: &str, query: &str) -> Result<&'static Param, String> {
    let params = block_params(block);
    if params.is_empty() {
        return Err(format!("no parameter table for {block:?}"));
    }
    let q = query.trim();
    if let Ok(id) = q.parse::<u16>() {
        return params
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("{block} has no parameter {id}"));
    }
    let short = |p: &Param| p.symbol.split_once('_').map_or(p.symbol, |(_, rest)| rest);
    let pick = |matches: Vec<&'static Param>| -> Option<Result<&'static Param, String>> {
        match matches.len() {
            0 => None,
            1 => Some(Ok(matches[0])),
            _ => Some(Err(format!(
                "{block}: {q:?} matches {}; use the symbol",
                matches
                    .iter()
                    .map(|p| format!("{} ({}, id {})", p.name, p.symbol, p.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    };
    let exact: Vec<_> = params
        .iter()
        .filter(|p| p.symbol.eq_ignore_ascii_case(q) || short(p).eq_ignore_ascii_case(q))
        .collect();
    if let Some(r) = pick(exact) {
        return r;
    }
    if let Some(p) = params.iter().find(|p| p.name.eq_ignore_ascii_case(q)) {
        return Ok(p);
    }
    let lower = q.to_lowercase();
    let partial: Vec<_> = params
        .iter()
        .filter(|p| {
            p.symbol.to_lowercase().contains(&lower) || p.name.to_lowercase().contains(&lower)
        })
        .collect();
    pick(partial).unwrap_or_else(|| Err(format!("{block} has no parameter matching {q:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_time_matches_the_unit() {
        let time = find_param("Delay", "time").unwrap();
        assert_eq!((time.id, time.symbol), (8, "DELAY_TIME"));
        // 375 ms was written as raw 3072 and read back from flash.
        assert_eq!(time.to_raw(375.0).unwrap(), 3072);
        assert!((time.display(3686).unwrap() - 450.0).abs() < 0.1);
        let ty = find_param("Delay2", "type").unwrap();
        assert_eq!((ty.id, ty.unit), (6, Unit::Enum));
    }

    #[test]
    fn measured_scales_match_the_unit() {
        // Display text the unit returned for these raw values (firmware 12).
        let hicut = find_param("Reverb", "REVERB_HICUT").unwrap();
        assert!(hicut.measured && hicut.log);
        assert_eq!(hicut.to_raw(2000.0).unwrap(), 32767);
        let time = find_param("Reverb", "REVERB_TIME").unwrap();
        assert_eq!(
            (time.unit, time.range()),
            (Unit::Seconds, Some((0.1, 100.0)))
        );
        let variac = find_param("Amp", "DISTORT_VARIAC").unwrap();
        assert_eq!(variac.to_raw(120.0).unwrap(), 45874);
        let predelay = find_param("Reverb", "REVERB_PREDELAY").unwrap();
        assert_eq!(predelay.range(), Some((0.0, 1000.0)));
        // Whole semitones: the unit cuts toward zero, so a value aims at the
        // middle of its step. Shift 9 starts between raw 44992 and 45056.
        let shift = find_param("Pitch", "PITCH_SHIFT1").unwrap();
        assert!(shift.stepped);
        assert!(shift.to_raw(9.0).unwrap() > 45056);
        assert!(shift.to_raw(-11.0).unwrap() < 16384 + 1365);
        assert_eq!(shift.to_raw(24.0).unwrap(), RAW_MAX);
        assert_eq!(shift.to_raw(0.0).unwrap(), 32767);
        // The Delay time stays from the catalog: tempo-synced when measured.
        assert!(!find_param("Delay", "DELAY_TIME").unwrap().measured);
    }

    #[test]
    fn list_options_were_read_on_the_unit() {
        let config = find_param("Delay", "DELAY_CONFIG").unwrap();
        assert_eq!(config.unit, Unit::Enum, "the catalog had it unverified");
        assert_eq!(config.options.len(), 8);
        assert_eq!(config.find_ordinal("Delay", "ping-pong"), Ok(2));
        assert_eq!(config.ordinal_name("Delay", 7), Some("SURROUND"));
        let sat = find_param("Amp", "DISTORT_SATSWITCH").unwrap();
        assert_eq!(sat.find_ordinal("Amp", "ON (IDEAL)"), Ok(2));
        assert_eq!(sat.find_ordinal("Amp", "on"), Ok(1), "exact beats partial");
        assert!(
            find_param("Chorus", "CHORUS_TEMPO")
                .unwrap()
                .find_ordinal("Chorus", "1/64")
                .is_ok()
        );
        assert!(
            find_param("Pitch", "PITCH_HARM1")
                .unwrap()
                .options
                .is_empty(),
            "names repeat"
        );
        // Type lists keep the type table's names.
        let ty = find_param("Reverb", "type").unwrap();
        assert_eq!(ty.ordinal_name("Reverb", 5), Some("Large Hall"));
        assert!(
            find_param("Delay", "DELAY_TIME")
                .unwrap()
                .find_ordinal("Delay", "x")
                .is_err()
        );
    }

    #[test]
    fn lookup_rules() {
        assert_eq!(find_param("Amp", "bass").unwrap().symbol, "DISTORT_BASS");
        assert_eq!(find_param("Amp", "DISTORT_TREBLE").unwrap().id, 10);
        assert_eq!(find_param("Amp", "7").unwrap().name, "Gain");
        assert!(find_param("Amp", "type").unwrap().is_type());
        assert!(!find_param("Delay", "config").unwrap().is_type());
        // Live ids of the type lists, read back against the stored types of a preset on an FM3.
        for (block, id) in [
            ("Amp", 6),
            ("Delay", 6),
            ("Reverb", 0),
            ("Chorus", 0),
            ("Drive", 0),
            ("Comp", 12),
        ] {
            let p = find_param(block, "type").unwrap();
            assert!(p.is_type() && p.id == id, "{block}: {p:?}");
        }
        assert_eq!(
            find_param("Cab", "level").unwrap().id,
            28,
            "the symbol wins over four captions"
        );
        assert_eq!(
            find_param("Cab", "proximity").unwrap().symbol,
            "CABINET_PROXIMITY1",
            "shared caption: lowest id"
        );
        assert_eq!(find_param("Amp", "gain").unwrap().symbol, "DISTORT_DRIVE");
        assert!(
            find_param("Amp", "freq").is_err(),
            "a partial match must be unique"
        );
        assert!(find_param("Nope", "x").is_err());
        let gain = find_param("Amp", "gain").unwrap();
        assert_eq!(gain.to_raw(5.0).unwrap(), 32767);
        assert!(gain.to_raw(11.0).is_err());
    }

    #[test]
    fn log_ranges_round_trip() {
        let p = block_params("Amp")
            .iter()
            .find(|p| p.log)
            .expect("a log parameter");
        let (lo, hi) = p.range().unwrap();
        let mid = (lo * hi).sqrt();
        let raw = p.to_raw(mid).unwrap();
        assert!((raw as i32 - 32767).abs() <= 1);
        assert!((p.display(raw).unwrap() - mid).abs() / mid < 1e-3);
    }

    #[test]
    fn every_block_family_is_addressable() {
        for b in blocks() {
            assert!(
                crate::body::effect_base(b).is_some(),
                "{b} has no effect id"
            );
        }
    }
}
