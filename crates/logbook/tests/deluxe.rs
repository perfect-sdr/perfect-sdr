//! Four invented contacts as Ham Radio Deluxe 6.10 writes them, in each of its forms.
use perfect_sdr_logbook::{
    Contact,
    arrive::{Source, read},
};

const ADIF: &[u8] = include_bytes!("deluxe/export.adi");
const ADX: &[u8] = include_bytes!("deluxe/export.adx");
const BACKUP: &[u8] = include_bytes!("deluxe/backup.xml");
const DATABASE: &[u8] = include_bytes!("deluxe/logbook.hrdsql");
const TABLE: &[u8] = include_bytes!("deluxe/export.csv");

/// All that a contact has, but for the distance, what every one of them has, and what was not sent.
fn told(contact: &Contact) -> String {
    let common = ["STATION_CALLSIGN", "OPERATOR", "OWNER_CALLSIGN"];
    for name in common {
        assert_eq!(contact.get(name), "N0CALL", "{name}");
    }
    assert_eq!(contact.get("MY_GRIDSQUARE"), "IO91");
    let shown = |name: &str| {
        !common.contains(&name) && !["MY_GRIDSQUARE", "DISTANCE", "PRIMARY_KEY"].contains(&name)
    };
    let fields = contact
        .fields
        .iter()
        .filter(|(name, value)| shown(name) && *value != "N");
    let lines: Vec<_> = fields
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    lines.join("|").replace("\r\n", "\n")
}

#[test]
fn every_form_brings_the_same_contacts() {
    let expected = [
        "BAND=20m|CALL=Q1ABC|EQSL_QSLRDATE=20261206|EQSL_QSLSDATE=20261205|EQSL_QSL_RCVD=Y|EQSL_QSL_SENT=Y|\
         FREQ=14.025|GRIDSQUARE=JO62|LOTW_QSLRDATE=20261204|LOTW_QSLSDATE=20261203|LOTW_QSL_RCVD=Y|LOTW_QSL_SENT=Y|\
         MODE=CW|QSLRDATE=20261215|QSLSDATE=20261202|QSL_RCVD=Y|QSL_RCVD_VIA=B|QSL_SENT=Y|QSL_SENT_VIA=B|\
         QSO_DATE=20261201|QSO_DATE_OFF=20261201|RST_RCVD=579|RST_SENT=599|TIME_OFF=102045|TIME_ON=101530",
        "ADDRESS=Jörg Beispiel\nTeststraße 1\n50667 Köln|BAND=40m|CALL=Q2XYZ|COMMENT=Grüße: ç ş ğ ö ü|\
         FREQ=7.09|MODE=SSB|NAME=Jörg|NOTES=Line one\nLine two ç ş ğ|QSO_DATE=20261205|QSO_DATE_OFF=20261205|\
         QTH=Köln|RST_RCVD=57|RST_SENT=59|SUBMODE=LSB|TIME_OFF=181230|TIME_ON=180000",
        "BAND=2m|CALL=Q3AAA|FREQ=144.174|MODE=FT8|MY_ANTENNA=9 el Yagi|MY_RIG=Test Radio 1000|\
         QSO_DATE=20261210|QSO_DATE_OFF=20261210|RIG=Their Radio|RST_RCVD=-12|RST_SENT=-07|TIME_OFF=073130|\
         TIME_ON=073015|TX_PWR=25.5|USER_DEFINED_0=custom value 1",
        "BAND=70cm|BAND_RX=2m|CALL=Q4BBB|FREQ=435.25|FREQ_RX=145.96|MODE=FM|PROP_MODE=SAT|QSO_DATE=20261220|\
         QSO_DATE_OFF=20261221|RST_RCVD=59|RST_SENT=59|SAT_MODE=U/V|SAT_NAME=AO-91|TIME_OFF=000415|TIME_ON=235830",
    ];
    for (file, source) in [
        (ADIF, Source::Deluxe),
        (ADX, Source::Deluxe),
        (BACKUP, Source::DeluxeBackup),
        (DATABASE, Source::DeluxeDatabase),
        (TABLE, Source::DeluxeTable),
    ] {
        let found = read(file).unwrap();
        assert_eq!((found.source, found.incomplete), (source, 0));
        let contacts: Vec<_> = found.contacts.iter().map(told).collect();
        assert_eq!(contacts, expected, "{source:?}");
        let distance = found.contacts[0].get("DISTANCE");
        assert!(distance.starts_with("963"), "{source:?}: {distance}");
    }
}
