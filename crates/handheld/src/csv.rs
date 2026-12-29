// SPDX-License-Identifier: MPL-2.0

//! Lists of channels as CHIRP and others exchange them: one line for each channel, with the names of the columns in the
//! first line.

use crate::channel::{Channel, Power, Tone};
use crate::family::Family;
use crate::uvk5::is_air;

const HEAD: &str = "Location,Name,Frequency,Duplex,Offset,Tone,rToneFreq,cToneFreq,DtcsCode,DtcsPolarity,RxDtcsCode,CrossMode,Mode,TStep,Skip,Power,Comment,URCALL,RPT1CALL,RPT2CALL,DVCODE";

fn quoted(text: &str) -> String {
    match text.contains([',', '"', '\n']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text.into(),
    }
}

fn mhz(hz: u32) -> String {
    format!("{}.{:06}", hz / 1_000_000, hz % 1_000_000)
}

pub fn to_csv(channels: impl IntoIterator<Item = (usize, Channel)>) -> String {
    let mut text = format!("{HEAD}\r\n");
    for (number, c) in channels {
        let (duplex, offset) = match c.send {
            None => ("off", 0),
            Some(send) if send == c.receive => ("", 0),
            Some(send) if send.abs_diff(c.receive) >= 70_000_000 => ("split", send),
            Some(send) if send > c.receive => ("+", send - c.receive),
            Some(send) => ("-", c.receive - send),
        };
        let kind = |tone: Tone| match tone {
            Tone::None => "",
            Tone::Ctcss(_) => "Tone",
            Tone::Dcs(..) => "DTCS",
        };
        let (send, receive) = (c.send_tone, c.receive_tone);
        let mode = match (send, receive) {
            (Tone::None, Tone::None) => "",
            (Tone::Ctcss(_), Tone::None) => "Tone",
            (Tone::Ctcss(a), Tone::Ctcss(b)) if a == b => "TSQL",
            (Tone::Dcs(a, _), Tone::Dcs(b, _)) if a == b => "DTCS",
            _ => "Cross",
        };
        let tone = |tone: Tone| match tone {
            Tone::Ctcss(_) => tone.to_string(),
            _ => "88.5".into(),
        };
        let code = |tone: Tone| match tone {
            Tone::Dcs(code, _) => format!("{code:03}"),
            _ => "023".into(),
        };
        let turned = |tone: Tone| {
            if matches!(tone, Tone::Dcs(_, true)) {
                'R'
            } else {
                'N'
            }
        };
        let fields = [
            number.to_string(),
            quoted(&c.name),
            mhz(c.receive),
            duplex.into(),
            mhz(offset),
            mode.into(),
            tone(send),
            tone(receive),
            code(send),
            format!("{}{}", turned(send), turned(receive)),
            code(receive),
            match mode {
                "Cross" => format!("{}->{}", kind(send), kind(receive)),
                _ => "Tone->Tone".into(),
            },
            if c.wide { "FM" } else { "NFM" }.into(),
            "5.00".into(),
            if c.scan { "" } else { "S" }.into(),
            match c.power {
                Power::High => "4.0W",
                Power::Low => "1.0W",
                Power::Middle => "2.0W",
            }
            .into(),
        ];
        text += &fields.join(",");
        text += ",,,,,\r\n";
    }
    text
}

fn split(line: &str) -> Vec<String> {
    let (mut fields, mut field, mut inside) = (Vec::new(), String::new(), false);
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' if inside && letters.peek() == Some(&'"') => {
                letters.next();
                field.push('"');
            }
            '"' => inside = !inside,
            ',' if !inside => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

/// The channels with their numbers, and what is wrong with the lines that were left out.
#[allow(clippy::type_complexity)]
pub fn from_csv(
    text: &str,
    family: Family,
) -> Result<(Vec<(usize, Channel)>, Vec<String>), String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let head = split(lines.next().unwrap_or(""));
    let place = |name: &str| {
        head.iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };
    if place("Frequency").is_none() || place("Location").is_none() {
        return Err(
            "This is no list of channels: the columns Location and Frequency are missing".into(),
        );
    }
    let (mut channels, mut wrong) = (Vec::new(), Vec::new());
    for (number, line) in lines.enumerate().filter(|l| !l.1.trim().is_empty()) {
        let fields = split(line);
        let field = |name: &str| {
            place(name)
                .and_then(|p| fields.get(p))
                .map_or("", |f| f.trim())
        };
        match channel(field, family) {
            Ok(Some(channel)) => channels.push(channel),
            Ok(None) => {}
            Err(e) => wrong.push(format!("Line {}: {e}", number + 2)),
        }
    }
    Ok((channels, wrong))
}

fn hz(text: &str) -> Result<u32, String> {
    let mhz: f64 = text
        .parse()
        .map_err(|_| format!("\"{text}\" is no frequency"))?;
    Ok((mhz * 1e6).round().clamp(0.0, 4e9) as u32)
}

fn channel<'a>(
    field: impl Fn(&str) -> &'a str,
    family: Family,
) -> Result<Option<(usize, Channel)>, String> {
    if field("Frequency").is_empty() {
        return Ok(None);
    }
    let number = field("Location");
    let number = number
        .parse()
        .map_err(|_| format!("\"{number}\" is no channel"))?;
    let mode = field("Mode");
    let receive = hz(field("Frequency"))?;
    // A UV-K5 takes AM by itself in the band of the airplanes.
    let is_air = family == Family::UvK5 && is_air(receive);
    if !["FM", "NFM", ""].contains(&mode) && !(mode == "AM" && is_air) {
        return Err(format!("the radio has no {mode}"));
    }
    let offset = || hz(field("Offset"));
    let send = match field("Duplex") {
        "" => Some(receive),
        "+" => Some(receive.saturating_add(offset()?)),
        "-" => Some(receive.saturating_sub(offset()?)),
        "split" => Some(offset()?),
        "off" => None,
        other => return Err(format!("\"{other}\" is no direction of the offset")),
    };
    let polarity = field("DtcsPolarity");
    let ctcss = |name: &str| field(name).parse::<Tone>();
    let dcs = |name: &str, side: usize| {
        let turned = polarity.as_bytes().get(side) == Some(&b'R');
        // Older files have only one code for both.
        let code = Some(field(name))
            .filter(|c| !c.is_empty())
            .unwrap_or(field("DtcsCode"));
        format!("D{code}{}", if turned { 'I' } else { 'N' }).parse::<Tone>()
    };
    let (send_tone, receive_tone) = match field("Tone") {
        "" => (Tone::None, Tone::None),
        "Tone" => (ctcss("rToneFreq")?, Tone::None),
        "TSQL" => (ctcss("cToneFreq")?, ctcss("cToneFreq")?),
        "DTCS" => (dcs("DtcsCode", 0)?, dcs("DtcsCode", 1)?),
        "Cross" => {
            let (send, receive) = field("CrossMode").split_once("->").unwrap_or(("", ""));
            let send = match send {
                "Tone" => ctcss("rToneFreq")?,
                "DTCS" => dcs("DtcsCode", 0)?,
                _ => Tone::None,
            };
            let receive = match receive {
                "Tone" => ctcss("cToneFreq")?,
                "DTCS" => dcs("RxDtcsCode", 1)?,
                _ => Tone::None,
            };
            (send, receive)
        }
        other => return Err(format!("\"{other}\" is no kind of tone")),
    };
    let power = field("Power").trim_end_matches(['W', 'w']).parse::<f64>();
    family.possible(receive)?;
    // Where the radio cannot send, it only receives.
    let send = send.filter(|s| family.possible(*s).is_ok());
    let channel = Channel {
        name: family.usual(field("Name")),
        receive,
        send,
        receive_tone,
        send_tone,
        power: match power {
            Ok(watts) if watts < 1.5 => Power::Low,
            Ok(watts) if watts < 3.0 && family == Family::UvK5 => Power::Middle,
            _ => Power::High,
        },
        wide: mode != "NFM",
        scan: field("Skip") != "S",
    };
    Ok(Some((number, channel)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up;

    #[test]
    fn there_and_back() {
        let mut channels: Vec<_> = made_up::image().channels().collect();
        let first = channels[0].1.clone();
        let more = [
            (Tone::Ctcss(670), Tone::Ctcss(670)),
            (Tone::Ctcss(670), Tone::Ctcss(744)),
            (Tone::Dcs(23, true), Tone::Dcs(23, false)),
            (Tone::Dcs(23, false), Tone::Ctcss(885)),
            (Tone::None, Tone::Dcs(754, true)),
        ];
        for (i, (send_tone, receive_tone)) in more.into_iter().enumerate() {
            let channel = Channel {
                name: format!("A,\"{i}"),
                receive: 437_800_000,
                send: (i > 0).then_some(145_990_000),
                send_tone,
                receive_tone,
                power: Power::Low,
                wide: false,
                scan: false,
            };
            channels.push((100 + i, channel));
        }
        let text = to_csv(channels.clone());
        assert_eq!(from_csv(&text, Family::Uv5r), Ok((channels, vec![])));
        assert_eq!(first.send, Some(first.receive));
    }

    #[test]
    fn says_what_does_not_fit() {
        let text = "Location,Name,Frequency,Duplex,Offset,Mode\n\
            1,good,145.500000,,0.600000,FM\n\n\
            2,far,1296.0,,0,FM\n3,digital,145.5,,0,DMR\n4,,,,,\n5,listen,145.5,-,60,FM\n";
        let (channels, wrong) = from_csv(text, Family::Uv5r).unwrap();
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0].1.name, "GOOD");
        assert_eq!(channels[1].1.send, None);
        assert_eq!(wrong.len(), 2);
        assert!(
            wrong[0].starts_with("Line 4") && wrong[1].contains("DMR"),
            "{wrong:?}"
        );
        assert!(from_csv("hello", Family::Uv5r).is_err());
    }

    #[test]
    fn every_radio_takes_what_it_can() {
        let text = "Location,Name,Frequency,Duplex,Offset,Mode,Power\n\
            1,Tower,118.275,off,0,AM,5W\n2,Calling,433.5,,0,FM,2W\n3,pmr 1!,446.00625,,0,NFM,1W\n";
        let (channels, wrong) = from_csv(text, Family::UvK5).unwrap();
        assert!(wrong.is_empty(), "{wrong:?}");
        assert_eq!(channels[0].1.name, "Tower");
        assert_eq!(channels[1].1.power, Power::Middle);
        let (channels, wrong) = from_csv(text, Family::UvB5).unwrap();
        assert_eq!((channels.len(), wrong.len()), (2, 1));
        assert_eq!(channels[0].1.name, "CALLI");
        assert_eq!(channels[1].1.name, "PMR 1");
        let (channels, _) = from_csv(text, Family::Bf888s).unwrap();
        assert_eq!(channels[0].1.name, "");
    }
}
