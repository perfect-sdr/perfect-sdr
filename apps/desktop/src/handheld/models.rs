// SPDX-License-Identifier: MPL-2.0

//! The kinds of handheld radios that can be in the list, and a drawing for each.
//!
//! The drawings are our own and made from a few parts: body, antenna, knobs, display and keys. They show what sort of
//! radio it is and are no portraits; radios that look nearly the same share one.

use std::fmt::Write;
use std::sync::OnceLock;

use perfect_sdr_handheld::Family;

/// The kind that was there first.
pub const UV_5R: &str = "Baofeng UV-5R";
/// For all that are not in the list.
pub const ANOTHER: &str = "Another radio";
/// What is typed to find one.
pub const FIND: &str = "Find a model";

/// These have a memory that `perfect_sdr_handheld` knows. It asks the radio itself before it does anything.
const PROGRAMMED: &[(Family, &[&str])] = &[
    (
        Family::Uv5r,
        &[
            UV_5R,
            "Baofeng UV-5R Plus",
            "Baofeng UV-5RA",
            "Baofeng UV-5RE",
            "Baofeng UV-5X",
            "Baofeng GT-3",
            "Baofeng GT-5R",
            "Retevis RT-5R",
            "Retevis RT5RV",
            "Rugged RH5R",
            "Radioddity UV-5R EX",
            "Ansoko A-5R",
        ],
    ),
    (
        Family::UvK5,
        &[
            "Quansheng UV-K5",
            "Quansheng UV-K5 (8)",
            "Quansheng UV-K5 (99)",
            "Quansheng UV-K6",
            "Retevis RA79",
            "MaxTalker TK-6",
        ],
    ),
    (Family::Bf888s, &["Baofeng BF-888S", "Retevis H777"]),
    (Family::BfT1, &["Baofeng BF-T1"]),
    (Family::UvB5, &["Baofeng UV-B5", "Baofeng UV-B6"]),
    (Family::Uv3r, &["Baofeng UV-3R"]),
    (Family::ThUv3r, &["TYT TH-UV3R"]),
    (Family::ThUv3r25, &["TYT TH-UV3R-25"]),
    (Family::Th350, &["TYT TH-350"]),
    (Family::Th350Us, &["TYT TH-350 US"]),
    (Family::Uv82, &["Baofeng UV-82"]),
    (Family::Uv82hp, &["Baofeng UV-82HP", "Tenway UV-82 Pro"]),
    (
        Family::BfF8hp,
        &[
            "Baofeng BF-F8HP",
            "Baofeng UV-5XP",
            "Intek KT-980HP",
            "Radioddity GA-5S",
            "TIDRADIO TD-UV5R TriPower",
            "TechSide TI-F8+",
            "TechSide TS-T9+",
            "Tenway UV-5R Pro",
        ],
    ),
    (
        Family::Uv9r,
        &[
            "Baofeng UV-9R",
            "Baofeng UV-82WP",
            "Baofeng GT-3WP",
            "Rugged RH5X",
            "Baofeng UV-9R Plus",
            "Baofeng UV-9R Pro",
            "Baofeng BF-A58",
            "Retevis RT6",
        ],
    ),
    (Family::Uv17Pro, &["Baofeng UV-17 Pro", "Baofeng UV-25"]),
    (Family::Uv17, &["Baofeng UV-17"]),
    (Family::Uv13Pro, &["Baofeng UV-13 Pro"]),
    (Family::Rt620, &["Radtel RT-620"]),
    (Family::Ga510Later, &["Radioddity GA-510 V2"]),
    (
        Family::Uv5rm,
        &[
            "Baofeng UV-5RM",
            "Baofeng UV-5RH",
            "Baofeng UV-17R",
            "Baofeng UV-21 Pro",
            "Baofeng K5 Plus",
            "Baofeng 5RM",
            "MaxTalker MT-5RM",
            "MaxTalker P15",
        ],
    ),
    (
        Family::Uv17ProGps,
        &[
            "Baofeng UV-17 Pro GPS",
            "Baofeng UV-21 Pro GPS",
            "Baofeng UV-28",
            "Baofeng GM-21",
            "Radioddity GM-30 Plus",
            "Radioddity GM-30 Pro",
        ],
    ),
    (Family::Uv5rmPlus, &["Baofeng UV-5RM Plus"]),
    (Family::BfF8hpPro, &["Baofeng BF-F8HP Pro"]),
    (Family::BfK6, &["Baofeng BF-K6"]),
    (Family::Uv5rMini, &["Baofeng UV-5R Mini"]),
    (
        Family::BfA58s,
        &["Baofeng BF-A58S", "Baofeng UV-82III", "Baofeng UV-S9X3"],
    ),
    (Family::Bf5rx, &["Baofeng 5RX"]),
    (Family::Uv5rx3, &["Baofeng UV-5RX3"]),
    (Family::Uv82x3, &["Baofeng UV-82X3"]),
    (Family::Uv5gPro, &["Baofeng UV-5G Pro"]),
    (Family::F11, &["Baofeng F-11"]),
    (Family::Uv5g, &["Radioddity UV-5G"]),
    (Family::Uv6, &["Baofeng UV-6"]),
    (Family::BjUv55, &["Baojie BJ-UV55"]),
    (Family::Uv6r, &["Baofeng UV-6R"]),
    (Family::Uv5x3, &["BTECH UV-5X3"]),
    (Family::Uv5r3, &["MTC UV-5R-3"]),
    (Family::GmrsV1, &["BTECH GMRS-V1"]),
    (Family::GmrsV2, &["BTECH GMRS-V2", "BTECH MURS-V2"]),
    (Family::MursV1, &["BTECH MURS-V1"]),
    (Family::Gm5rh, &["Baofeng GM-5RH", "Radioddity UV-5G Plus"]),
    (Family::Uv5gMini, &["Baofeng UV-5G Mini"]),
    (
        Family::Uv17rPlus,
        &["Baofeng UV-17R Plus", "Baofeng UV-21 Pro V2"],
    ),
    (Family::Uv32, &["Baofeng UV-28 Plus", "Baofeng UV-32"]),
    (Family::TdH8, &["TIDRADIO TD-H8", "TIDRADIO TD-UV68"]),
    (Family::TdH8G3, &["TIDRADIO TD-H8 (3rd generation)"]),
    (Family::TdH8G4, &["TIDRADIO TD-H8 (4th generation)"]),
    (Family::TdH9, &["TIDRADIO TD-H9"]),
    (Family::TdH3, &["TIDRADIO TD-H3"]),
    (Family::Rt730, &["Radtel RT-730"]),
    (
        Family::Bf888sAlike,
        &[
            "Baofeng BF-M4",
            "Ansoko A-8S",
            "Arcshell AR-5",
            "Arcshell AR-6",
            "Greaval GV-8S",
            "Greaval GV-9S",
            "Maverick RA-100",
            "MaxTalker MT-8S",
            "Radioddity GA-2S",
            "Retevis H777 Plus",
            "Tenway TW-325",
        ],
    ),
    (
        Family::Bf1904,
        &["Baofeng BF-1901", "Baofeng BF-1904", "Maverick RA-425"],
    ),
    (Family::Bf1909, &["Baofeng BF-1909"]),
    (Family::Mp31, &["Baofeng MP31"]),
    (Family::Za758, &["Zartek ZA-758"]),
    (Family::Px777, &["Puxing PX-777", "Puxing PX-328"]),
    (Family::Px2r, &["Puxing PX-2R"]),
    (Family::Dr135, &["Alinco DR-135T"]),
    (Family::Dr735, &["Alinco DR-735T", "Alinco DR-735E"]),
    (Family::Dr235, &["Alinco DR-235T"]),
    (Family::Dr435, &["Alinco DR-435T"]),
    (Family::Dr03, &["Alinco DR-03T"]),
    (Family::Dr06, &["Alinco DR-06T"]),
    (Family::Dj596, &["Alinco DJ-596"]),
    (Family::Dj175, &["Alinco DJ-175"]),
    (Family::Jt220m, &["Jetstream JT220M"]),
    (Family::DjG7eg, &["Alinco DJ-G7E"]),
    (Family::DjG7t, &["Alinco DJ-G7T"]),
    (Family::Lt725uv, &["Luiton LT-725UV"]),
    (
        Family::Bj218,
        &["Baojie BJ-218", "Zastone BJ-218", "Hesenate BJ-218"],
    ),
    (Family::Bj318, &["Baojie BJ-318"]),
    (Family::V8Plus, &["Weierwei VEV-V8 Plus"]),
    (Family::V6, &["Weierwei VEV-V6"]),
    (Family::M6, &["KSUN M6"]),
    (Family::Nc630a, &["KYD NC-630A", "Plant-Tours MT-700"]),
    (Family::Ip620, &["KYD IP-620"]),
    (Family::D9000, &["Zastone ZT-D9000"]),
    (
        Family::Fd268a,
        &[
            "Feidaxin FD-268A",
            "Feidaxin FD-288A",
            "Feidaxin FD-150A",
            "Feidaxin FD-160A",
        ],
    ),
    (
        Family::Fd268b,
        &[
            "Feidaxin FD-268B",
            "Feidaxin FD-288B",
            "Feidaxin FD-450A",
            "Feidaxin FD-460A",
        ],
    ),
    (Family::Fd460uh, &["Feidaxin FD-460UH"]),
    (Family::Bj9900, &["Baojie BJ-9900"]),
    (Family::T18, &["Radtel T18"]),
    (Family::H777h, &["Retevis H777H"]),
    (Family::H777v4, &["Retevis H777 V4"]),
    (Family::Rt21h, &["Retevis RT21H"]),
    (Family::Rb17, &["Retevis RB17", "Retevis RB617"]),
    (Family::Rb15, &["Retevis RB15"]),
    (Family::Rb615, &["Retevis RB615"]),
    (Family::Rb17a, &["Retevis RB17A"]),
    (Family::Rb17v, &["Retevis RB17V"]),
    (Family::Rb18, &["Retevis RB18"]),
    (Family::Rb618, &["Retevis RB618"]),
    (Family::Rb19, &["Retevis RB19"]),
    (Family::Rb19p, &["Retevis RB19P"]),
    (Family::Rb619, &["Retevis RB619"]),
    (Family::Rt22s, &["Retevis RT22S"]),
    (Family::Rb29, &["Retevis RB29", "Retevis RB629"]),
    (Family::Rb75, &["Retevis RB75"]),
    (Family::Rb85, &["Retevis RB85"]),
    (Family::Rt18, &["Retevis RT18"]),
    (Family::Rb87, &["Retevis RB87"]),
    (Family::Rt47, &["Retevis RT47"]),
    (Family::Rt47v, &["Retevis RT47V"]),
    (Family::Rt647, &["Retevis RT647"]),
    (Family::Rt68, &["Retevis RT68", "Retevis RT668"]),
    (Family::Rt15, &["Retevis RT15"]),
    (Family::Rt20, &["Retevis RT20"]),
    (Family::BfV8a, &["Baofeng BF-V8A"]),
    (Family::FrsB1, &["BTECH FRS-B1"]),
    (Family::BfT20frs, &["Baofeng BF-T20FRS"]),
    (Family::Ar63, &["Abbree AR-63"]),
    (Family::Rb23, &["Retevis RB23"]),
    (Family::Rb26, &["Retevis RB26"]),
    (Family::Rb626, &["Retevis RB626"]),
    (Family::Rb89, &["Retevis RB89"]),
    (Family::Rb28, &["Retevis RB28"]),
    (Family::Rb28b, &["Retevis RB28B"]),
    (Family::Rb628, &["Retevis RB628"]),
    (Family::Rb628b, &["Retevis RB628B"]),
    (Family::Rb48, &["Retevis RB48"]),
    (Family::Rb648, &["Retevis RB648"]),
    (Family::Rt19, &["Retevis RT19"]),
    (Family::Rt619, &["Retevis RT619"]),
    (Family::Rt40b, &["Retevis RT40B"]),
    (Family::Rt76, &["Retevis RT76"]),
    (Family::Rt86, &["Retevis RT86"]),
    (Family::Rt86a, &["Retevis RT86A"]),
    (Family::Rt86s, &["Retevis RT86S"]),
    (Family::Rt21, &["Retevis RT21"]),
    (Family::Rt1, &["Retevis RT1"]),
    (Family::Rt23, &["Retevis RT23"]),
    (Family::Rt26, &["Retevis RT26"]),
    (Family::Rt87, &["Retevis RT87"]),
    (Family::TdQ8a, &["TDXone TD-Q8A"]),
    (Family::Br3, &["Boristone BR-3"]),
    (Family::HgUv98, &["Lanchonlh HG-UV98"]),
    (Family::X3Plus, &["Boblov X3Plus"]),
    (Family::TgUv2p, &["Quansheng TG-UV2+"]),
    (Family::KgUv920, &["Wouxun KG-UV920P-A"]),
    (Family::Bcm220, &["BridgeCom BCM-220"]),
    (Family::Tk260, &["Kenwood TK-260"]),
    (Family::Tk270, &["Kenwood TK-270"]),
    (Family::Tk272, &["Kenwood TK-272"]),
    (Family::Tk278, &["Kenwood TK-278"]),
    (Family::Tk360, &["Kenwood TK-360"]),
    (Family::Tk370, &["Kenwood TK-370"]),
    (Family::Tk372, &["Kenwood TK-372"]),
    (Family::Tk378, &["Kenwood TK-378"]),
    (Family::Tk760, &["Kenwood TK-760"]),
    (Family::Tk762, &["Kenwood TK-762"]),
    (Family::Tk768, &["Kenwood TK-768"]),
    (Family::Tk860, &["Kenwood TK-860"]),
    (Family::Tk862, &["Kenwood TK-862"]),
    (Family::Tk868, &["Kenwood TK-868"]),
    (Family::Tk7102, &["Kenwood TK-7102"]),
    (Family::Tk8102, &["Kenwood TK-8102"]),
    (Family::Tk7108, &["Kenwood TK-7108"]),
    (Family::Tk8108, &["Kenwood TK-8108"]),
    (Family::Tk2140k, &["Kenwood TK-2140K"]),
    (Family::Tk3140k, &["Kenwood TK-3140K"]),
    (Family::Tk3140k2, &["Kenwood TK-3140K2"]),
    (Family::Tk3140k3, &["Kenwood TK-3140K3"]),
    (Family::Tk280, &["Kenwood TK-280"]),
    (Family::Tk380, &["Kenwood TK-380"]),
    (Family::Tk780, &["Kenwood TK-780"]),
    (Family::Tk880, &["Kenwood TK-880"]),
    (Family::Tk260g, &["Kenwood TK-260G"]),
    (Family::Tk270g, &["Kenwood TK-270G"]),
    (Family::Tk272g, &["Kenwood TK-272G"]),
    (Family::Tk278g, &["Kenwood TK-278G"]),
    (Family::Tk360g, &["Kenwood TK-360G"]),
    (Family::Tk370g, &["Kenwood TK-370G"]),
    (Family::Tk372g, &["Kenwood TK-372G"]),
    (Family::Tk378g, &["Kenwood TK-378G"]),
    (Family::Tk388g, &["Kenwood TK-388G"]),
    (Family::Tk760g, &["Kenwood TK-760G"]),
    (Family::Tk762g, &["Kenwood TK-762G"]),
    (Family::Tk768g, &["Kenwood TK-768G"]),
    (Family::Tk860g, &["Kenwood TK-860G"]),
    (Family::Tk862g, &["Kenwood TK-862G"]),
    (Family::Tk868g, &["Kenwood TK-868G"]),
    (Family::Tk11, &["Quansheng TK11"]),
    (Family::Termn8r, &["AnyTone TERMN-8R"]),
    (Family::Px888k, &["Puxing PX-888K"]),
    (Family::Uv50x3, &["BTECH UV-50X3"]),
    (Family::Rt98, &["Retevis RT98", "AnyTone AT-779UV"]),
    (Family::Ha1uv, &["Retevis HA1UV"]),
    (Family::Rt880g, &["Radtel RT-880G"]),
    (Family::Uvl15w, &["TYT UVL-15W"]),
    (Family::Ha2, &["Retevis HA2", "Ailunce HA2"]),
    (
        Family::Uv58Plus,
        &["Ruyage UV58 Plus", "Radtel RT-890", "Iradio UV-5118 Plus"],
    ),
    (
        Family::Ar518,
        &[
            "Abbree AR-518",
            "Iradio UV-5118",
            "Hiroyasu UV-5118",
            "Socotran UV-5118",
            "Jianpai FT-UV78",
            "Radtel RT-850",
            "Ruyage UV58",
        ],
    ),
    (Family::TdM11, &["TIDRADIO TD-M11 (22 channels)"]),
    (Family::TdM11Small, &["TIDRADIO TD-M11 (16 channels)"]),
    (Family::Obltr8r, &["AnyTone OBLTR-8R"]),
    (Family::At5189, &["AnyTone AT-5189"]),
    (Family::At5888uv3, &["AnyTone AT-5888UVIII"]),
    (Family::Rt21v, &["Retevis RT21V"]),
    (Family::Rt29, &["Retevis RT29 (70 cm)"]),
    (Family::Rt29v, &["Retevis RT29 (2 m)"]),
    (
        Family::Rt22,
        &[
            "Retevis RT22",
            "Retevis RT22 FRS",
            "Retevis RT622",
            "Baofeng BF-T20",
            "LUITON LT-316",
            "TIDRADIO TD-M8",
            "WLN KD-C1",
            "Zastone ZT-X6",
        ],
    ),
    (Family::W31e, &["Baofeng W31E"]),
    (Family::KdC1t, &["WLN KD-C1T"]),
    (
        Family::BfT8,
        &["Baofeng BF-T8", "Baofeng BF-U9", "Arcshell AR-8"],
    ),
    (Family::Rt16, &["Retevis RT16"]),
    (Family::Rb27, &["Retevis RB27"]),
    (Family::Rb27b, &["Retevis RB27B"]),
    (Family::Rb27v, &["Retevis RB27V"]),
    (Family::Rb627b, &["Retevis RB627B"]),
    (Family::FrsA1, &["BTECH FRS-A1"]),
    (Family::Rt470, &["Radtel RT-470"]),
    (Family::Rt470l, &["Radtel RT-470L", "Hiroyasu HI-8811"]),
    (Family::Rt470x, &["Radtel RT-470X"]),
    (Family::Rt630, &["Radtel RT-495", "Radtel RT-630"]),
    (Family::UvA37, &["Anysecu UV-A37", "Abbree AR-730"]),
    (Family::A36plus, &["Talkpod A36plus"]),
    (Family::Rt900, &["Radtel RT-900"]),
    (Family::Rt910, &["Radtel RT-910"]),
    (Family::Gs10b, &["Radioddity GS-10B"]),
    (Family::Rt920, &["Radtel RT-920"]),
    (Family::Bj7800, &["Bajeton BJ7800"]),
    (
        Family::Rt490,
        &[
            "Radtel RT-490",
            "MML JC-8629",
            "Socotran FB-8629",
            "Jianpai 8800 Plus",
            "Boristone 8RS",
            "Abbree AR-869",
            "HamGeek HG-590",
        ],
    ),
    (Family::Ga510, &["Radioddity GA-510", "TIDRADIO TD-H6"]),
    (Family::Ra85, &["Retevis RA85", "Retevis RA685"]),
    (Family::ArF5, &["Abbree AR-F5"]),
    (
        Family::Shx8800,
        &["SenhaiX 8800", "Cignus XTR-5", "Anysecu AC-580"],
    ),
    (Family::Gs5b, &["Radioddity GS-5B"]),
    (Family::ThUv88, &["TYT TH-UV88", "Retevis RT85"]),
    (Family::ThUvf8f, &["TYT TH-UVF8F"]),
    (Family::ThUvf1, &["TYT TH-UVF1"]),
    (Family::ThUvf8d, &["TYT TH-UVF8D"]),
    (Family::ThUv8000, &["TYT TH-UV8000D", "TYT TH-UV8000E"]),
    (Family::Rh5rV2, &["Rugged RH5R-V2"]),
    (Family::ThUv98, &["TYT TH-UV98"]),
    (Family::Ra89, &["Retevis RA89"]),
    (Family::Ra89r, &["Retevis RA89R"]),
    (Family::P2, &["Retevis P2", "Retevis P62"]),
    (Family::Qrz1, &["Explorer QRZ-1"]),
    (
        Family::R2,
        &["Radioddity R2", "Retevis RT24", "Retevis H777S"],
    ),
    (Family::Rt24v, &["Retevis RT24V"]),
    (Family::Rt24V2, &["Retevis RT24 V2"]),
    (Family::Rb17p, &["Retevis RB17P"]),
    (
        Family::Rh5Pro,
        &[
            "Baofeng BF-5RH Pro",
            "Baofeng UV-5RH Pro",
            "Baofeng UV-5RM Plus GPS",
        ],
    ),
    (Family::Uv5rmPro, &["Baofeng UV-5RM Pro"]),
    (Family::Ft4xr, &["Yaesu FT-4XR"]),
    (Family::Ft4xe, &["Yaesu FT-4XE"]),
    (Family::Ft4vr, &["Yaesu FT-4VR"]),
    (Family::Ft65r, &["Yaesu FT-65R"]),
    (Family::Ft65e, &["Yaesu FT-65E"]),
    (Family::Ft25r, &["Yaesu FT-25R"]),
    (Family::IcV80, &["Icom IC-V80", "Icom IC-V80E"]),
    (Family::IcT70, &["Icom IC-T70A", "Icom IC-T70E"]),
    (Family::IcV86, &["Icom IC-V86"]),
    (Family::Ic2300, &["Icom IC-2300H"]),
    (Family::Ic2200, &["Icom IC-2200H"]),
    (Family::Ic2730, &["Icom IC-2730A"]),
    (Family::Ic2730e, &["Icom IC-2730E"]),
    (Family::Ic2720, &["Icom IC-2720H"]),
    (Family::Ic2820, &["Icom IC-2820H"]),
    (Family::Id31, &["Icom ID-31A"]),
    (Family::Id51, &["Icom ID-51A", "Icom ID-51E"]),
    (Family::Id51Plus, &["Icom ID-51A Plus", "Icom ID-51E Plus"]),
    (
        Family::Id51Plus2,
        &["Icom ID-51A Plus2", "Icom ID-51E Plus2"],
    ),
    (Family::Id4100, &["Icom ID-4100A", "Icom ID-4100E"]),
    (Family::Id880, &["Icom ID-880H"]),
    (Family::Id80, &["Icom ID-80H"]),
    (Family::Id800, &["Icom ID-800H"]),
    (Family::IcP7, &["Icom IC-P7", "Icom IC-E7"]),
    (
        Family::IcE90,
        &["Icom IC-E90", "Icom IC-T90", "Icom IC-T90A"],
    ),
    (Family::Id5100, &["Icom ID-5100A", "Icom ID-5100E"]),
    (Family::IcT10, &["Icom IC-T10"]),
    (Family::Uv2501, &["BTECH UV-2501", "BTECH UV-5001"]),
    (Family::Uv2501220, &["BTECH UV-2501+220"]),
    (
        Family::Mini8900,
        &["WACCOM MINI-8900", "Juentai JT-6188 Plus"],
    ),
    (Family::KtUv980, &["QYT KT-UV980", "Jetstream JT2705M"]),
    (
        Family::Kt8900,
        &[
            "QYT KT8900",
            "Juentai JT-6188 Mini",
            "Sainsonic GT-890",
            "Zastone MP-300",
            "Luiton LT-588UV",
        ],
    ),
    (Family::Kt8900r, &["QYT KT8900R"]),
    (Family::Uv25x2, &["BTECH UV-25X2", "BTECH UV-50X2"]),
    (Family::Uv25x4, &["BTECH UV-25X4"]),
    (
        Family::Kt7900d,
        &["QYT KT7900D", "Surecom S-KT8900D", "Radioddity QB25"],
    ),
    (Family::Kt8900d, &["QYT KT8900D"]),
    (Family::Kt5800, &["QYT KT5800", "QYT KT980 Plus"]),
    (Family::Kt8r, &["QYT KT-8R"]),
    (Family::KtWp12, &["QYT KT-WP12", "Anysecu WP-9900"]),
    (Family::Kt5000, &["QYT KT-5000"]),
    (Family::Ft60, &["Yaesu FT-60R", "Yaesu FT-60E"]),
    (Family::Ft50, &["Yaesu FT-50R"]),
    (Family::Vx6, &["Yaesu VX-6R", "Yaesu VX-6E"]),
    (Family::Vx3, &["Yaesu VX-3R", "Yaesu VX-3E"]),
    (Family::Vx2, &["Yaesu VX-2R", "Yaesu VX-2E"]),
    (Family::Vx7, &["Yaesu VX-7R"]),
    (Family::Vx5, &["Yaesu VX-5R"]),
    (Family::Vx8r, &["Yaesu VX-8R", "Yaesu VX-8E"]),
    (Family::Vx8dr, &["Yaesu VX-8DR", "Yaesu VX-8DE"]),
    (Family::Vx8ge, &["Yaesu VX-8GR", "Yaesu VX-8GE"]),
    (Family::Vx170, &["Yaesu VX-170"]),
    (Family::Vx150, &["Yaesu VX-150"]),
    (Family::Vx1, &["Yaesu VX-1R"]),
    (Family::Vx177, &["Yaesu VX-177"]),
    (Family::Ft1802, &["Yaesu FT-1802M"]),
    (Family::Ft1500, &["Yaesu FT-1500M"]),
    (Family::Ft90, &["Yaesu FT-90R"]),
    (Family::Ft2800, &["Yaesu FT-2800M"]),
    (Family::Ft2900, &["Yaesu FT-2900", "Yaesu FT-1900"]),
    (Family::Ft70d, &["Yaesu FT-70DR", "Yaesu FT-70DE"]),
    (Family::Ft1d, &["Yaesu FT1DR", "Yaesu FT1DE"]),
    (Family::Ft2d, &["Yaesu FT2DR", "Yaesu FT2DE"]),
    (Family::Ft2dLater, &["Yaesu FT2DR v2", "Yaesu FT2DE v2"]),
    (Family::Ft3d, &["Yaesu FT3DR", "Yaesu FT3DE"]),
    (Family::Ft5d, &["Yaesu FT5DR", "Yaesu FT5DE"]),
    (Family::Ftm3200d, &["Yaesu FTM-3200DR", "Yaesu FTM-3200DE"]),
    (Family::Ftm7250d, &["Yaesu FTM-7250DR", "Yaesu FTM-7250DE"]),
    (
        Family::Ft7800,
        &[
            "Yaesu FT-7800R",
            "Yaesu FT-7800E",
            "Yaesu FT-7900R",
            "Yaesu FT-7900E",
        ],
    ),
    (Family::Ft8800, &["Yaesu FT-8800R", "Yaesu FT-8800E"]),
    (Family::Ft8100, &["Yaesu FT-8100R"]),
    (Family::Ft8000, &["Yaesu FT-8000R"]),
    (Family::Ft7100, &["Yaesu FT-7100M"]),
    (Family::Ft8900, &["Yaesu FT-8900R", "Yaesu FT-8900E"]),
    (Family::At778uv, &["AnyTone AT-778UV"]),
    (Family::At5888uv, &["AnyTone AT-5888UV"]),
    (Family::Hr2040, &["Intek HR-2040"]),
    (Family::Db50m, &["Polmar DB-50M"]),
    (Family::Db750x, &["Powerwerx DB-750X"]),
    (
        Family::Th9000d144,
        &[
            "TYT TH-9000D 144",
            "TYT TH-9000D Plus 144",
            "Luiton LT-580 VHF",
            "Retevis RT9000D 136-174",
        ],
    ),
    (
        Family::Th9000d220,
        &[
            "TYT TH-9000D 220",
            "TYT TH-9000D Plus 220",
            "Retevis RT9000D 220-260",
        ],
    ),
    (
        Family::Th9000d440,
        &[
            "TYT TH-9000D 440",
            "TYT TH-9000D Plus 440",
            "Luiton LT-580 UHF",
            "Retevis RT9000D 400-490",
        ],
    ),
    (Family::Rt9000d66, &["Retevis RT9000D 66-88"]),
    (Family::At778uvVox, &["AnyTone AT-778UV VOX"]),
    (Family::Rt95, &["Retevis RT95"]),
    (Family::Rt95Vox, &["Retevis RT95 VOX"]),
    (Family::MicronUv, &["CRT Micron UV"]),
    (Family::MicronUvV2, &["CRT Micron UV V2"]),
    (Family::Dbr2500, &["Midland DBR2500"]),
    (Family::YcM04vus, &["Yedro YC-M04VUS"]),
    (Family::Vv898, &["Leixen VV-898", "LUITON LT-898UV"]),
    (Family::Vv898s, &["Leixen VV-898S", "Leixen VV-898E"]),
    (
        Family::Vv898sTwin,
        &["Leixen VV-898S Dual Bank", "Jetstream JT270MH"],
    ),
    (Family::Jt270m, &["Jetstream JT270M"]),
    (
        Family::TmD710,
        &[
            "Kenwood TM-D710A",
            "Kenwood TM-D710E",
            "Kenwood TM-D710GA",
            "Kenwood TM-D710GE",
        ],
    ),
    (Family::TmV71, &["Kenwood TM-V71A", "Kenwood TM-V71E"]),
    (Family::ThD72, &["Kenwood TH-D72A", "Kenwood TH-D72E"]),
    (Family::ThF6, &["Kenwood TH-F6A"]),
    (Family::ThF7, &["Kenwood TH-F7E"]),
    (
        Family::ThK2,
        &[
            "Kenwood TH-K2AT",
            "Kenwood TH-K2A",
            "Kenwood TH-K2E",
            "Kenwood TH-K2ET",
        ],
    ),
    (Family::Tm271, &["Kenwood TM-271A", "Kenwood TM-271E"]),
    (Family::Tm281, &["Kenwood TM-281A", "Kenwood TM-281E"]),
    (Family::Tm471, &["Kenwood TM-471A", "Kenwood TM-471E"]),
    (Family::ThG71, &["Kenwood TH-G71A", "Kenwood TH-G71E"]),
    (
        Family::ThD7,
        &["Kenwood TH-D7A", "Kenwood TH-D7E", "Kenwood TH-D7G"],
    ),
    (Family::TmD700, &["Kenwood TM-D700A", "Kenwood TM-D700E"]),
    (Family::TmG707, &["Kenwood TM-G707A", "Kenwood TM-G707E"]),
    (Family::TmV7, &["Kenwood TM-V7A", "Kenwood TM-V7E"]),
    (Family::ThD74, &["Kenwood TH-D74A", "Kenwood TH-D74E"]),
    (Family::ThD75, &["Kenwood TH-D75A", "Kenwood TH-D75E"]),
    (Family::ThK20, &["Kenwood TH-K20A", "Kenwood TH-K20E"]),
    (Family::Th9800, &["TYT TH-9800"]),
    (Family::Th7800, &["TYT TH-7800"]),
    (Family::Ma1, &["Retevis MA1"]),
    (Family::IcV82, &["Icom IC-V82"]),
    (Family::IcU82, &["Icom IC-U82"]),
    (Family::IcT7h, &["Icom IC-T7H"]),
    (Family::IcT8a, &["Icom IC-T8A"]),
    (Family::IcQ7, &["Icom IC-Q7A", "Icom IC-Q7E"]),
    (Family::IcW32a, &["Icom IC-W32A"]),
    (Family::IcW32e, &["Icom IC-W32E"]),
    (Family::Ic2100, &["Icom IC-2100H"]),
    (Family::Ic208, &["Icom IC-208H", "Icom IC-E208"]),
    (Family::UvK1, &["Quansheng UV-K1"]),
    (Family::UvK5F4hwn, &["Quansheng UV-K5 F4HWN 4"]),
    (
        Family::UvK1F4hwn,
        &["Quansheng UV-K1 F4HWN", "Quansheng UV-K5 V3 F4HWN"],
    ),
    (Family::UvK5Dondji, &["Quansheng UV-K5 V3 Dondji"]),
    (Family::KgUv8d, &["Wouxun KG-UV8D"]),
    (Family::KgUv8dPlus, &["Wouxun KG-UV8D Plus"]),
    (Family::KgUv8e, &["Wouxun KG-UV8E"]),
    (
        Family::Kg935g,
        &[
            "Wouxun KG-935G",
            "Wouxun KG-935G Plus",
            "Wouxun KG-935H",
            "Wouxun KG-UV8H",
        ],
    ),
    (
        Family::KgXs20g,
        &["Wouxun KG-XS20G", "Wouxun KG-XS20G Plus", "Wouxun KG-XS20H"],
    ),
    (Family::KgWv50, &["Wouxun KG-WV50"]),
    (Family::KgUv96g, &["Wouxun KG-UV96G"]),
    (
        Family::KgUv9d,
        &[
            "Wouxun KG-UV9D Plus",
            "Wouxun KG-UV9K",
            "Wouxun KG-UV9PX",
            "Wouxun KG-UV9GX",
            "Wouxun KG-UV9G Pro",
        ],
    ),
    (
        Family::KgUv980p,
        &[
            "Wouxun KG-UV980P",
            "Wouxun KG-1000G",
            "Wouxun KG-1000G Plus",
        ],
    ),
    (
        Family::KgUvd1p,
        &["Wouxun KG-UVD1P", "Wouxun KG-UV2D", "Wouxun KG-UV3D"],
    ),
    (Family::KgUv6, &["Wouxun KG-UV6D", "Wouxun KG-UV6X"]),
    (Family::Kg816, &["Wouxun KG-816", "Wouxun KG-818"]),
    (Family::Kg805g, &["Wouxun KG-805G"]),
];

/// What a radio has in its memory, if it can be read here.
pub fn family_of(kind: &str) -> Option<Family> {
    let found = PROGRAMMED.iter().find(|(_, all)| all.contains(&kind));
    found.map(|(family, _)| *family)
}

/// Display: how it is lit.
#[derive(Clone, Copy, PartialEq)]
enum Ink {
    Blue,
    Orange,
    Gray,
    Green,
    /// A colored one.
    Color,
}

/// What is on the front, from the top.
#[derive(Clone, Copy)]
enum Part {
    /// Height and light of the display.
    Screen(f32, Ink),
    /// A wide key in this color.
    Bar(u32),
    /// Two keys beside each other.
    Pair,
    /// Four small ones around a large one.
    Cross,
    Keys(usize, usize),
    /// Holes or slots of the speaker, and its height.
    Holes(f32),
    Slots(f32),
    Space(f32),
}
use Part::*;

struct Look {
    /// Width, height and how round the corners are.
    body: (f32, f32, f32),
    color: u32,
    /// Height and width of the antenna. Radios for the car have none.
    antenna: (f32, f32),
    /// How many knobs, and whether the antenna is on the right.
    knobs: usize,
    right: bool,
    /// A line around the front, for radios that stand rain and falls.
    rim: Option<u32>,
    parts: &'static [Part],
}

const PLAIN: Look = Look {
    body: (120.0, 340.0, 12.0),
    color: 0x2c2e33,
    antenna: (150.0, 14.0),
    knobs: 1,
    right: false,
    rim: None,
    parts: &[Screen(62.0, Ink::Gray), Pair, Holes(40.0), Keys(4, 3)],
};

/// The looks with the radios that have them.
const MODELS: &[(Look, &[&str])] = &[
    (
        Look {
            body: (124.0, 350.0, 11.0),
            parts: &[
                Screen(62.0, Ink::Blue),
                Bar(0xe8772a),
                Pair,
                Slots(38.0),
                Keys(4, 4),
            ],
            ..PLAIN
        },
        &[
            UV_5R,
            "Baofeng UV-5R Plus",
            "Baofeng UV-5RA",
            "Baofeng UV-5RE",
            "Baofeng UV-5R Mini",
            "Baofeng UV-5RM",
            "Baofeng UV-5RM Plus",
            "Baofeng UV-5RH",
            "Baofeng UV-5X",
            "Baofeng BF-K6",
            "Baofeng GT-5R",
            "Baofeng BF-F8HP",
            "Baofeng BF-F8HP Pro",
            "Baofeng GT-3",
            "Baofeng UV-6R",
            "Baofeng BF-5RH Pro",
            "Baofeng UV-5RH Pro",
            "Baofeng UV-5RM Plus GPS",
            "Baofeng UV-5RM Pro",
            "BTECH UV-5X3",
            "QYT KT-8R",
            "Retevis RT-5R",
            "Retevis RT5RV",
            "Rugged RH5R",
            "Radioddity UV-5R EX",
            "Ansoko A-5R",
            "Baofeng UV-5XP",
            "Intek KT-980HP",
            "Radioddity GA-5S",
            "TIDRADIO TD-UV5R TriPower",
            "TechSide TI-F8+",
            "TechSide TS-T9+",
            "Tenway UV-5R Pro",
            "Retevis RT85",
            "Abbree AR-F8",
            "Baofeng 5RX",
            "Baofeng UV-5RX3",
            "Baofeng UV-5G Pro",
            "Baofeng F-11",
            "Radioddity UV-5G",
            "MTC UV-5R-3",
            "BTECH GMRS-V1",
            "BTECH MURS-V1",
            "Baofeng GM-5RH",
            "Radioddity UV-5G Plus",
            "Baofeng UV-5G Mini",
            "Baofeng 5RM",
            "MaxTalker MT-5RM",
            "MaxTalker P15",
            "Radioddity GA-510",
            "Radioddity GA-510 V2",
            "TIDRADIO TD-H6",
            "Retevis RA85",
            "Retevis RA685",
            "Retevis HA1UV",
            "TYT UVL-15W",
            "Retevis HA2",
            "Ailunce HA2",
            "Abbree AR-F5",
            "TYT TH-UV98",
            "Retevis RA89",
            "Retevis RA89R",
            "Explorer QRZ-1",
        ],
    ),
    (
        Look {
            body: (130.0, 330.0, 16.0),
            color: 0x26282c,
            antenna: (165.0, 13.0),
            parts: &[
                Slots(44.0),
                Screen(56.0, Ink::Blue),
                Pair,
                Keys(4, 4),
                Space(10.0),
            ],
            ..PLAIN
        },
        &[
            "Baofeng UV-82",
            "Baofeng UV-82HP",
            "Tenway UV-82 Pro",
            "Baofeng UV-B5",
            "Baofeng UV-B6",
            "Baofeng UV-S9",
            "Baofeng UV-16",
            "Baofeng UV-82X3",
            "Baofeng UV-6",
            "Baojie BJ-UV55",
        ],
    ),
    (
        Look {
            body: (112.0, 270.0, 13.0),
            antenna: (95.0, 15.0),
            knobs: 2,
            parts: &[Space(18.0), Holes(110.0), Bar(0x44474e), Space(60.0)],
            ..PLAIN
        },
        &[
            "Baofeng BF-888S",
            "Kenwood TK-260",
            "Kenwood TK-270",
            "Kenwood TK-272",
            "Kenwood TK-278",
            "Kenwood TK-360",
            "Kenwood TK-370",
            "Kenwood TK-372",
            "Kenwood TK-378",
            "Kenwood TK-260G",
            "Kenwood TK-270G",
            "Kenwood TK-272G",
            "Kenwood TK-278G",
            "Kenwood TK-360G",
            "Kenwood TK-370G",
            "Kenwood TK-372G",
            "Kenwood TK-378G",
            "Kenwood TK-388G",
            "Kenwood TK-280",
            "Kenwood TK-380",
            "Kenwood TK-2140K",
            "Kenwood TK-3140K",
            "Kenwood TK-3140K2",
            "Kenwood TK-3140K3",
            "Weierwei VEV-V8 Plus",
            "Weierwei VEV-V6",
            "KSUN M6",
            "KYD NC-630A",
            "KYD IP-620",
            "Plant-Tours MT-700",
            "Retevis H777",
            "Retevis RT22",
            "Baofeng BF-T1",
            "Motorola CP040",
            "Motorola GP340",
            "Motorola DP2400e",
            "Motorola DP4400e",
            "Hytera PD505",
            "Hytera PD605",
            "Hytera BD505",
            "Kenwood TK-3401D",
            "Baofeng BF-M4",
            "Ansoko A-8S",
            "Arcshell AR-5",
            "Arcshell AR-6",
            "Greaval GV-8S",
            "Greaval GV-9S",
            "Maverick RA-100",
            "MaxTalker MT-8S",
            "Radioddity GA-2S",
            "Retevis H777 Plus",
            "Tenway TW-325",
            "Baofeng BF-1901",
            "Baofeng BF-1904",
            "Maverick RA-425",
            "Baofeng BF-1909",
            "Baofeng MP31",
            "Zartek ZA-758",
            "Radtel T18",
            "Retevis H777H",
            "Retevis H777 V4",
            "Retevis RT21H",
            "Retevis RB15",
            "Retevis RB615",
            "Retevis RB17",
            "Retevis RB617",
            "Retevis RB17A",
            "Retevis RB17V",
            "Retevis RB618",
            "Retevis RB619",
            "Retevis RB29",
            "Retevis RB629",
            "Retevis RB75",
            "Retevis RB85",
            "Retevis RT18",
            "Retevis RB87",
            "Retevis RT47",
            "Retevis RT47V",
            "Retevis RT647",
            "Retevis RT68",
            "Retevis RT668",
            "Retevis RT15",
            "Retevis RT20",
            "Baofeng BF-V8A",
            "BTECH FRS-B1",
            "Baofeng BF-T20FRS",
            "Abbree AR-63",
            "Retevis RB23",
            "Retevis RB26",
            "Retevis RB626",
            "Retevis RB89",
            "Retevis RB48",
            "Retevis RB648",
            "Retevis RT19",
            "Retevis RT619",
            "Retevis RT40B",
            "Retevis RT76",
            "Retevis RT86",
            "Retevis RT86A",
            "Retevis RT86S",
            "Retevis RT21",
            "Retevis RT21V",
            "Retevis RT29 (70 cm)",
            "Retevis RT29 (2 m)",
            "Retevis RT22 FRS",
            "Retevis RT622",
            "Baofeng BF-T20",
            "LUITON LT-316",
            "TIDRADIO TD-M8",
            "WLN KD-C1",
            "Zastone ZT-X6",
            "Baofeng W31E",
            "WLN KD-C1T",
            "Retevis P2",
            "Retevis P62",
            "Radioddity R2",
            "Retevis RT24",
            "Retevis H777S",
            "Retevis RT24V",
            "Retevis RT24 V2",
            "Retevis RB17P",
        ],
    ),
    (
        Look {
            body: (134.0, 330.0, 18.0),
            color: 0x25272a,
            antenna: (140.0, 16.0),
            rim: Some(0xd9862b),
            parts: &[
                Screen(56.0, Ink::Blue),
                Pair,
                Slots(34.0),
                Keys(4, 4),
                Space(8.0),
            ],
            ..PLAIN
        },
        &[
            "Baofeng UV-9R",
            "Baofeng UV-82WP",
            "Baofeng GT-3WP",
            "Rugged RH5X",
            "Baofeng UV-9R Plus",
            "Baofeng UV-9R Pro",
            "Baofeng UV-21 Pro",
            "Baofeng UV-21 Pro GPS",
            "Baofeng BF-A58",
            "Retevis RT6",
            "TYT TH-UV88",
            "TYT TH-UVF8F",
            "TYT TH-UVF1",
            "TYT TH-UVF8D",
            "TYT TH-UV3R",
            "TYT TH-UV3R-25",
            "TYT TH-UV8000D",
            "TYT TH-UV8000E",
            "TYT TH-350",
            "TYT TH-350 US",
            "Rugged RH5R-V2",
            "Radtel RT-620",
            "Baofeng BF-A58S",
            "Baofeng UV-82III",
            "Baofeng UV-S9X3",
        ],
    ),
    (
        Look {
            body: (122.0, 334.0, 14.0),
            color: 0x222428,
            antenna: (175.0, 12.0),
            parts: &[Screen(78.0, Ink::Color), Pair, Keys(4, 4), Slots(40.0)],
            ..PLAIN
        },
        &[
            "Baofeng UV-17 Pro",
            "Baofeng UV-17 Pro GPS",
            "Baofeng UV-17R",
            "Baofeng UV-13 Pro",
            "Baofeng UV-17",
            "Baofeng UV-25",
            "Baofeng UV-28",
            "Baofeng UV-32",
            "Baofeng DM-32UV",
            "Radtel RT-470",
            "Radtel RT-470L",
            "Radtel RT-470X",
            "Radtel RT-490",
            "Radtel RT-730",
            "Radtel RT-880",
            "Radtel RT-890",
            "Radtel RT-880G",
            "Ruyage UV58 Plus",
            "Iradio UV-5118 Plus",
            "Radtel RT-4D",
            "Radtel RT-950 Pro",
            "TIDRADIO TD-H8",
            "BTECH GMRS-V2",
            "Talkpod A36plus",
            "BTECH MURS-V2",
            "Baofeng UV-17R Plus",
            "Baofeng UV-21 Pro V2",
            "Baofeng UV-28 Plus",
            "TIDRADIO TD-UV68",
            "TIDRADIO TD-H8 (3rd generation)",
            "TIDRADIO TD-H8 (4th generation)",
            "Baofeng GM-21",
            "Radioddity GM-30 Plus",
            "Radioddity GM-30 Pro",
            "Hiroyasu HI-8811",
            "Radtel RT-495",
            "Radtel RT-630",
            "Anysecu UV-A37",
            "Abbree AR-730",
            "Radtel RT-900",
            "Radtel RT-910",
            "Radioddity GS-10B",
            "Radtel RT-920",
            "Bajeton BJ7800",
            "MML JC-8629",
            "Socotran FB-8629",
            "Jianpai 8800 Plus",
            "Boristone 8RS",
            "Abbree AR-869",
            "HamGeek HG-590",
            "SenhaiX 8800",
            "Cignus XTR-5",
            "Anysecu AC-580",
            "Radioddity GS-5B",
        ],
    ),
    (
        Look {
            body: (118.0, 318.0, 12.0),
            color: 0x2a2c30,
            antenna: (170.0, 12.0),
            parts: &[
                Slots(26.0),
                Screen(66.0, Ink::Gray),
                Keys(4, 1),
                Keys(4, 4),
                Space(14.0),
            ],
            ..PLAIN
        },
        &[
            "Quansheng UV-K5",
            "Baofeng K5 Plus",
            "Quansheng UV-K5 (8)",
            "Quansheng UV-K5 (99)",
            "Quansheng UV-K6",
            "Quansheng UV-K1",
            "Quansheng UV-K1 F4HWN",
            "Quansheng UV-K5 F4HWN 4",
            "Quansheng UV-K5 V3 F4HWN",
            "Quansheng UV-K5 V3 Dondji",
            "Quansheng TK-11",
            "Quansheng TG-UV2",
            "Retevis RA79",
            "MaxTalker TK-6",
        ],
    ),
    (
        Look {
            body: (114.0, 306.0, 14.0),
            color: 0x232529,
            antenna: (170.0, 12.0),
            parts: &[
                Screen(84.0, Ink::Color),
                Keys(4, 1),
                Keys(4, 4),
                Space(16.0),
            ],
            ..PLAIN
        },
        &["TIDRADIO TD-H3", "TIDRADIO TD-H3 Plus", "TIDRADIO TD-H9"],
    ),
    (
        Look {
            body: (118.0, 320.0, 20.0),
            color: 0x2b2d31,
            antenna: (160.0, 13.0),
            rim: Some(0x5a5e66),
            parts: &[Screen(76.0, Ink::Color), Cross, Holes(46.0), Space(30.0)],
            ..PLAIN
        },
        &[
            "BTECH UV-PRO",
            "BTECH GMRS-PRO",
            "Vero VR-N76",
            "Vero VR-N75",
            "Radioddity GA-5WB",
        ],
    ),
    (
        Look {
            body: (124.0, 346.0, 10.0),
            color: 0x27292d,
            antenna: (165.0, 13.0),
            knobs: 2,
            parts: &[
                Screen(80.0, Ink::Color),
                Pair,
                Keys(4, 1),
                Keys(4, 4),
                Slots(26.0),
            ],
            ..PLAIN
        },
        &[
            "AnyTone AT-D868UV",
            "AnyTone AT-D878UV",
            "AnyTone AT-D878UV Plus",
            "AnyTone AT-D878UVII Plus",
            "AnyTone AT-D168UV",
            "AnyTone AT-D890UV",
            "BTECH DMR-6X2",
            "BTECH DMR-6X2 PRO",
            "Alinco DJ-MD5X",
            "Ailunce HD1",
            "Ailunce HD2",
            "Retevis RT3S",
            "Retevis RT82",
            "Retevis RT84",
            "TYT MD-380",
            "TYT MD-390",
            "TYT MD-UV380",
            "TYT MD-UV390",
            "TYT MD-UV390 Plus",
            "TYT MD-2017",
            "Baofeng DM-1701",
            "Baofeng DM-1801",
            "Radioddity GD-77",
            "Radioddity GD-88",
            "Radioddity RD-5R",
        ],
    ),
    (
        Look {
            body: (128.0, 344.0, 14.0),
            color: 0x212327,
            antenna: (120.0, 17.0),
            knobs: 2,
            parts: &[
                Slots(36.0),
                Screen(72.0, Ink::Color),
                Cross,
                Keys(3, 4),
                Space(8.0),
            ],
            ..PLAIN
        },
        &[
            "Motorola DP4800e",
            "Motorola GP380",
            "Motorola R7",
            "Motorola XPR 7550e",
            "Hytera PD365",
            "Hytera PD785",
            "Hytera PD985",
            "Hytera HP705",
            "Hytera HP785",
        ],
    ),
    (
        Look {
            body: (130.0, 352.0, 13.0),
            color: 0x2a2c31,
            antenna: (165.0, 14.0),
            knobs: 2,
            parts: &[
                Screen(82.0, Ink::Color),
                Keys(4, 1),
                Slots(30.0),
                Keys(4, 4),
                Space(8.0),
            ],
            ..PLAIN
        },
        &[
            "Wouxun KG-UV8D",
            "Wouxun KG-UV8D Plus",
            "Wouxun KG-UV8E",
            "Wouxun KG-UV9D",
            "Wouxun KG-UV9D Plus",
            "Wouxun KG-UV9D Mate",
            "Wouxun KG-UV9PX",
            "Wouxun KG-Q10H",
            "Wouxun KG-935G",
            "Wouxun KG-935G Plus",
            "Wouxun KG-935H",
            "Wouxun KG-UV8H",
            "Wouxun KG-WV50",
            "Wouxun KG-UV96G",
            "Wouxun KG-UV9K",
            "Wouxun KG-UV9GX",
            "Wouxun KG-UV9G Pro",
        ],
    ),
    (
        Look {
            body: (120.0, 336.0, 9.0),
            parts: &[
                Screen(58.0, Ink::Orange),
                Pair,
                Slots(36.0),
                Keys(4, 4),
                Space(8.0),
            ],
            ..PLAIN
        },
        &[
            "Wouxun KG-UVD1P",
            "Wouxun KG-UV6D",
            "Wouxun KG-UV6X",
            "Wouxun KG-UV2D",
            "Wouxun KG-UV3D",
            "Wouxun KG-816",
            "Wouxun KG-818",
            "Wouxun KG-805G",
            "Puxing PX-777",
            "Puxing PX-328",
            "Puxing PX-2R",
            "Feidaxin FD-268A",
            "Feidaxin FD-268B",
            "Feidaxin FD-288A",
            "Feidaxin FD-288B",
            "Feidaxin FD-150A",
            "Feidaxin FD-160A",
            "Feidaxin FD-450A",
            "Feidaxin FD-460A",
            "Feidaxin FD-460UH",
            "Puxing PX-888K",
            "Retevis RT1",
            "Retevis RT23",
            "Retevis RT26",
            "Retevis RT87",
            "TDXone TD-Q8A",
            "Boristone BR-3",
            "Lanchonlh HG-UV98",
            "Boblov X3Plus",
            "Quansheng TG-UV2+",
            "Quansheng TK11",
            "AnyTone TERMN-8R",
            "AnyTone OBLTR-8R",
            "TIDRADIO TD-M11 (22 channels)",
            "TIDRADIO TD-M11 (16 channels)",
            "Abbree AR-518",
            "Iradio UV-5118",
            "Hiroyasu UV-5118",
            "Socotran UV-5118",
            "Jianpai FT-UV78",
            "Radtel RT-850",
            "Ruyage UV58",
        ],
    ),
    (
        Look {
            body: (116.0, 312.0, 9.0),
            color: 0x25272b,
            antenna: (155.0, 12.0),
            knobs: 1,
            right: true,
            parts: &[
                Holes(56.0),
                Screen(52.0, Ink::Gray),
                Keys(4, 1),
                Keys(4, 4),
                Space(6.0),
            ],
            ..PLAIN
        },
        &[
            "Yaesu FT-4XR",
            "Yaesu FT-4XE",
            "Yaesu FT-4VR",
            "Yaesu FT-25R",
            "Yaesu FT-65R",
            "Yaesu FT-65E",
            "Yaesu FT-252",
            "Yaesu FT-257",
            "Yaesu FT-270R",
            "Yaesu FT-277R",
        ],
    ),
    (
        Look {
            body: (124.0, 318.0, 10.0),
            color: 0x2d2f34,
            antenna: (165.0, 14.0),
            knobs: 2,
            right: true,
            parts: &[
                Holes(52.0),
                Screen(58.0, Ink::Orange),
                Keys(4, 4),
                Space(10.0),
            ],
            ..PLAIN
        },
        &[
            "Yaesu FT-60R",
            "Yaesu FT-60E",
            "Yaesu FT-50R",
            "Yaesu VX-150",
            "Yaesu VX-170",
            "Yaesu VX-177",
        ],
    ),
    (
        Look {
            body: (130.0, 290.0, 15.0),
            color: 0x303238,
            antenna: (160.0, 13.0),
            knobs: 1,
            right: true,
            rim: Some(0x7a7e86),
            parts: &[Screen(66.0, Ink::Gray), Keys(4, 4), Holes(40.0), Space(6.0)],
        },
        &[
            "Yaesu VX-5R",
            "Yaesu VX-6R",
            "Yaesu VX-6E",
            "Yaesu VX-7R",
            "Yaesu VX-8R",
            "Yaesu VX-8DR",
            "Yaesu VX-8GR",
            "Yaesu VX-8E",
            "Yaesu VX-8DE",
            "Yaesu VX-8GE",
            "Yaesu FT-70DR",
            "Yaesu FT-70DE",
        ],
    ),
    (
        Look {
            body: (104.0, 200.0, 12.0),
            color: 0x2f3136,
            antenna: (120.0, 10.0),
            right: true,
            parts: &[Screen(48.0, Ink::Orange), Keys(4, 3), Holes(34.0)],
            ..PLAIN
        },
        &[
            "Yaesu VX-1R",
            "Yaesu VX-2R",
            "Yaesu VX-3R",
            "Yaesu VX-3E",
            "Yaesu VX-2E",
            "Baofeng UV-3R",
            "Alinco DJ-C7",
        ],
    ),
    (
        Look {
            body: (134.0, 286.0, 11.0),
            color: 0x26282d,
            antenna: (165.0, 13.0),
            right: true,
            parts: &[
                Screen(132.0, Ink::Color),
                Keys(4, 1),
                Holes(56.0),
                Space(6.0),
            ],
            ..PLAIN
        },
        &[
            "Yaesu FT1DR",
            "Yaesu FT1DE",
            "Yaesu FT1XDR",
            "Yaesu FT2DR",
            "Yaesu FT2DE",
            "Yaesu FT2DR v2",
            "Yaesu FT2DE v2",
            "Yaesu FT3DR",
            "Yaesu FT3DE",
            "Yaesu FT5DR",
            "Yaesu FT5DE",
        ],
    ),
    (
        Look {
            body: (122.0, 300.0, 10.0),
            color: 0x292b30,
            antenna: (150.0, 13.0),
            right: true,
            parts: &[
                Screen(62.0, Ink::Gray),
                Holes(44.0),
                Keys(4, 4),
                Space(10.0),
            ],
            ..PLAIN
        },
        &[
            "Icom IC-T10",
            "Icom IC-T70A",
            "Icom IC-T70E",
            "Icom IC-T7H",
            "Icom IC-T8A",
            "Icom IC-Q7A",
            "Icom IC-Q7E",
            "Icom IC-W32A",
            "Icom IC-W32E",
            "Icom IC-T90A",
            "Icom IC-T90",
            "Icom IC-E90",
            "Icom IC-P7",
            "Icom IC-E7",
            "Icom IC-V80",
            "Icom IC-V80E",
            "Icom IC-V82",
            "Icom IC-U82",
            "Icom IC-V86",
            "Icom IC-U86",
            "Icom IC-91AD",
            "Icom IC-92AD",
            "Icom IC-E92D",
        ],
    ),
    (
        Look {
            body: (126.0, 292.0, 13.0),
            color: 0x25272b,
            antenna: (155.0, 13.0),
            right: true,
            parts: &[Screen(102.0, Ink::Color), Cross, Holes(58.0), Space(6.0)],
            ..PLAIN
        },
        &[
            "Icom ID-80H",
            "Icom ID-31A",
            "Icom ID-31E",
            "Icom ID-31E Plus",
            "Icom ID-50A",
            "Icom ID-50E",
            "Icom ID-51A",
            "Icom ID-51E",
            "Icom ID-51A Plus",
            "Icom ID-51E Plus",
            "Icom ID-51A Plus2",
            "Icom ID-51E Plus2",
            "Icom ID-52A",
            "Icom ID-52E",
            "Icom ID-52A Plus",
            "Icom ID-52E Plus",
        ],
    ),
    (
        Look {
            body: (124.0, 316.0, 10.0),
            color: 0x282a2f,
            antenna: (165.0, 14.0),
            right: true,
            parts: &[Screen(92.0, Ink::Color), Cross, Keys(4, 4), Slots(24.0)],
            ..PLAIN
        },
        &[
            "Kenwood TH-D74A",
            "Kenwood TH-D74E",
            "Kenwood TH-D75A",
            "Kenwood TH-D75E",
        ],
    ),
    (
        Look {
            body: (120.0, 306.0, 10.0),
            color: 0x2c2e34,
            antenna: (155.0, 13.0),
            right: true,
            parts: &[
                Holes(48.0),
                Screen(58.0, Ink::Orange),
                Pair,
                Keys(4, 4),
                Space(6.0),
            ],
            ..PLAIN
        },
        &[
            "Kenwood TH-D7A",
            "Kenwood TH-D7E",
            "Kenwood TH-D7G",
            "Kenwood TH-D72A",
            "Kenwood TH-D72E",
            "Kenwood TH-F6A",
            "Kenwood TH-F7E",
            "Kenwood TH-G71A",
            "Kenwood TH-G71E",
            "Kenwood TH-K20A",
            "Kenwood TH-K20E",
            "Kenwood TH-K2AT",
            "Kenwood TH-K2A",
            "Kenwood TH-K2E",
            "Kenwood TH-K2ET",
            "Alinco DJ-596",
            "Alinco DJ-175",
            "Alinco DJ-V57T",
            "Alinco DJ-V57E",
            "Alinco DJ-G7T",
            "Alinco DJ-G7E",
            "Alinco DJ-VX50",
        ],
    ),
    (
        Look {
            body: (118.0, 240.0, 22.0),
            color: 0x3a3d44,
            antenna: (80.0, 16.0),
            knobs: 0,
            rim: Some(0xe0a32e),
            parts: &[Screen(54.0, Ink::Green), Cross, Holes(54.0), Space(6.0)],
            ..PLAIN
        },
        &[
            "Motorola T82 Extreme",
            "Motorola T92 H2O",
            "Motorola XT420",
            "Midland G7 Pro",
            "Midland G9 Pro",
            "Midland XT50",
            "Midland GXT1000",
            "Retevis RB18",
            "Retevis RB19",
            "Retevis RB19P",
            "Retevis RT22S",
            "Retevis RB28",
            "Retevis RB28B",
            "Retevis RB628",
            "Retevis RB628B",
            "Baofeng BF-T8",
            "Baofeng BF-U9",
            "Arcshell AR-8",
            "Retevis RT16",
            "Retevis RB27",
            "Retevis RB27B",
            "Retevis RB27V",
            "Retevis RB627B",
            "BTECH FRS-A1",
        ],
    ),
    (
        Look {
            body: (124.0, 330.0, 11.0),
            antenna: (190.0, 14.0),
            parts: &[
                Screen(60.0, Ink::Orange),
                Keys(4, 1),
                Holes(70.0),
                Keys(4, 1),
                Space(20.0),
            ],
            ..PLAIN
        },
        &[
            "Midland Alan 42 DS",
            "President Randy II",
            "President Randy III",
        ],
    ),
    (
        Look {
            body: (124.0, 318.0, 11.0),
            color: 0x27292e,
            antenna: (175.0, 11.0),
            knobs: 2,
            parts: &[
                Slots(30.0),
                Screen(74.0, Ink::Orange),
                Keys(4, 1),
                Keys(4, 4),
                Space(8.0),
            ],
            ..PLAIN
        },
        &[
            "Uniden BC75XLT",
            "Uniden BC125AT",
            "Uniden UBC75XLT",
            "Uniden UBC125XLT",
            "Uniden BCD436HP",
            "Uniden SDS100",
            "Uniden SDS100E",
            "Icom IC-R6",
            "Icom IC-R30",
            "Alinco DJ-X11",
            "Alinco DJ-X100",
        ],
    ),
    (
        // For the car: no antenna on it.
        Look {
            body: (188.0, 112.0, 9.0),
            color: 0x26282d,
            antenna: (0.0, 0.0),
            knobs: 0,
            parts: &[Screen(58.0, Ink::Color), Keys(6, 1)],
            ..PLAIN
        },
        &[
            "Wouxun KG-UV980P",
            "Wouxun KG-UV920P-A",
            "Wouxun KG-1000G",
            "Wouxun KG-1000G Plus",
            "BTECH UV-2501",
            "BTECH UV-5001",
            "BTECH UV-2501+220",
            "WACCOM MINI-8900",
            "Juentai JT-6188 Plus",
            "QYT KT-UV980",
            "Jetstream JT2705M",
            "QYT KT8900",
            "Juentai JT-6188 Mini",
            "Sainsonic GT-890",
            "Zastone MP-300",
            "Luiton LT-588UV",
            "QYT KT8900R",
            "BTECH UV-25X2",
            "BTECH UV-50X2",
            "BTECH UV-25X4",
            "QYT KT7900D",
            "Surecom S-KT8900D",
            "Radioddity QB25",
            "QYT KT8900D",
            "QYT KT5800",
            "QYT KT980 Plus",
            "QYT KT-WP12",
            "Anysecu WP-9900",
            "QYT KT-5000",
            "AnyTone AT-778UV",
            "AnyTone AT-5888UV",
            "Intek HR-2040",
            "Polmar DB-50M",
            "Powerwerx DB-750X",
            "AnyTone AT-5189",
            "AnyTone AT-5888UVIII",
            "BTECH UV-50X3",
            "Retevis RT98",
            "AnyTone AT-779UV",
            "TYT TH-9000D 144",
            "TYT TH-9000D Plus 144",
            "Luiton LT-580 VHF",
            "Retevis RT9000D 136-174",
            "TYT TH-9000D 220",
            "TYT TH-9000D Plus 220",
            "Retevis RT9000D 220-260",
            "TYT TH-9000D 440",
            "TYT TH-9000D Plus 440",
            "Luiton LT-580 UHF",
            "Retevis RT9000D 400-490",
            "Retevis RT9000D 66-88",
            "AnyTone AT-778UV VOX",
            "Retevis RT95",
            "Retevis RT95 VOX",
            "CRT Micron UV",
            "CRT Micron UV V2",
            "Midland DBR2500",
            "Yedro YC-M04VUS",
            "TYT TH-9800",
            "TYT TH-7800",
            "Retevis MA1",
            "Yaesu FT-1802M",
            "Yaesu FT-1500M",
            "Yaesu FT-90R",
            "Yaesu FT-2800M",
            "Yaesu FT-2900",
            "Yaesu FT-1900",
            "Icom IC-2300H",
            "Icom IC-2200H",
            "Alinco DR-135T",
            "Alinco DR-735T",
            "BridgeCom BCM-220",
            "Kenwood TK-760",
            "Kenwood TK-762",
            "Kenwood TK-768",
            "Kenwood TK-860",
            "Kenwood TK-862",
            "Kenwood TK-868",
            "Kenwood TK-760G",
            "Kenwood TK-762G",
            "Kenwood TK-768G",
            "Kenwood TK-860G",
            "Kenwood TK-862G",
            "Kenwood TK-868G",
            "Kenwood TK-780",
            "Kenwood TK-880",
            "Kenwood TK-7102",
            "Kenwood TK-8102",
            "Kenwood TK-7108",
            "Kenwood TK-8108",
            "Alinco DR-735E",
            "Alinco DR-235T",
            "Alinco DR-435T",
            "Alinco DR-03T",
            "Alinco DR-06T",
            "Jetstream JT220M",
            "Icom IC-2100H",
            "Icom IC-208H",
            "Icom IC-E208",
            "Icom IC-2730A",
            "Icom IC-2730E",
            "Icom IC-2720H",
            "Icom IC-2820H",
            "Icom ID-880H",
            "Icom ID-800H",
            "Icom ID-4100A",
            "Icom ID-4100E",
            "Icom ID-5100A",
            "Icom ID-5100E",
            "Yaesu FTM-3200DR",
            "Yaesu FTM-3200DE",
            "Yaesu FTM-7250DR",
            "Yaesu FTM-7250DE",
            "Kenwood TM-D710A",
            "Kenwood TM-D710E",
            "Kenwood TM-D710GA",
            "Kenwood TM-D710GE",
            "Kenwood TM-V71A",
            "Kenwood TM-V71E",
            "Kenwood TM-D700A",
            "Kenwood TM-D700E",
            "Kenwood TM-G707A",
            "Kenwood TM-G707E",
            "Kenwood TM-V7A",
            "Kenwood TM-V7E",
            "Kenwood TM-271A",
            "Kenwood TM-271E",
            "Kenwood TM-281A",
            "Kenwood TM-281E",
            "Kenwood TM-471A",
            "Kenwood TM-471E",
            "Leixen VV-898",
            "Luiton LT-725UV",
            "Baojie BJ-218",
            "Zastone BJ-218",
            "Hesenate BJ-218",
            "Zastone ZT-D9000",
            "Baojie BJ-318",
            "Baojie BJ-9900",
            "Leixen VV-898S",
            "Leixen VV-898E",
            "Leixen VV-898S Dual Bank",
            "LUITON LT-898UV",
            "Jetstream JT270M",
            "Jetstream JT270MH",
            "Yaesu FT-7800R",
            "Yaesu FT-7800E",
            "Yaesu FT-7900R",
            "Yaesu FT-7900E",
            "Yaesu FT-8800R",
            "Yaesu FT-8100R",
            "Yaesu FT-8000R",
            "Yaesu FT-7100M",
            "Yaesu FT-8800E",
            "Yaesu FT-8900R",
            "Yaesu FT-8900E",
            "Wouxun KG-XS20G",
            "Wouxun KG-XS20G Plus",
            "Wouxun KG-XS20H",
        ],
    ),
    (PLAIN, &[ANOTHER]),
];

/// All of them by their names, the one for every other radio at the end.
pub fn kinds() -> Vec<&'static str> {
    static ALL: OnceLock<Vec<&'static str>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut all: Vec<_> = MODELS.iter().flat_map(|m| m.1).copied().collect();
        all.sort_by_key(|k| (*k == ANOTHER, k.to_lowercase()));
        all
    });
    all.clone()
}

/// Only letters and digits, so that `ft60` finds the FT-60R.
fn plain(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Those that have every typed word. The one for all others is always there.
pub fn models_like(typed: &str) -> Vec<&'static str> {
    let words: Vec<String> = typed.split_whitespace().map(plain).collect();
    let fits = |kind: &&'static str| {
        let name = plain(kind);
        *kind == ANOTHER || words.iter().all(|w| name.contains(w))
    };
    kinds().into_iter().filter(fits).collect()
}

/// The place of its look, the same for radios that look the same.
fn look_of(kind: &str) -> usize {
    let place = MODELS.iter().position(|m| m.1.contains(&kind));
    place.unwrap_or(MODELS.len() - 1)
}

/// The color with more light, or with less.
fn lit(color: u32, by: i32) -> String {
    let part = |shift: u32| (((color >> shift) & 0xff) as i32 + by).clamp(0, 255);
    format!("#{:02x}{:02x}{:02x}", part(16), part(8), part(0))
}

/// Digits as on a display: they are drawn, because not every system has the same letters.
fn digits(svg: &mut String, text: &str, (x, y): (f32, f32), high: f32, color: &str) {
    // Top, right above, right below, bottom, left below, left above, middle.
    const ON: [u8; 10] = [
        0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
        0b1111111, 0b1101111,
    ];
    let (w, h) = (high * 0.5, high / 2.0);
    let mut x = x;
    let mut path = String::new();
    for letter in text.chars() {
        let Some(digit) = letter.to_digit(10) else {
            let _ = write!(path, "M{:.1} {:.1}h.1", x - high * 0.05, y + high);
            x += high * 0.26;
            continue;
        };
        let lines = [
            (0.0, 0.0, w, 0.0),
            (w, 0.0, 0.0, h),
            (w, h, 0.0, h),
            (0.0, high, w, 0.0),
            (0.0, h, 0.0, h),
            (0.0, 0.0, 0.0, h),
            (0.0, h, w, 0.0),
        ];
        for (i, (from, down, right, below)) in lines.into_iter().enumerate() {
            if ON[digit as usize] >> i & 1 == 1 {
                let _ = write!(
                    path,
                    "M{:.1} {:.1}l{right:.1} {below:.1}",
                    x + from,
                    y + down
                );
            }
        }
        x += high * 0.9;
    }
    let _ = write!(
        svg,
        r#"<path d="{path}" fill="none" stroke="{color}" stroke-width="{:.1}" stroke-linecap="round"/>"#,
        high * 0.12
    );
}

/// Draws a rectangle with round corners.
struct Pen(String);

impl Pen {
    #[allow(clippy::too_many_arguments)]
    fn block(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: &str, line: &str) {
        let _ = write!(
            self.0,
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="{r:.1}" fill="{fill}" stroke="{line}"/>"#
        );
    }
}

/// The drawing of a radio, this many units high.
pub fn drawing(kind: &str, high: u32) -> (usize, String) {
    let place = look_of(kind);
    let look = &MODELS[place].0;
    let (width, height, round) = look.body;
    let is_for_cars = look.antenna.0 == 0.0;
    let top = match is_for_cars {
        true => 280.0 - height / 2.0,
        false => 544.0 - height,
    };
    let left = 100.0 - width / 2.0;
    let mut pen = Pen(String::new());
    let wide = high as f32 * 300.0 / 840.0;
    let _ = write!(
        pen.0,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{wide:.0}" height="{high}" viewBox="0 0 200 560"><defs><linearGradient id="b" x1="0" x2="1"><stop offset="0" stop-color="{}"/><stop offset=".13" stop-color="{}"/><stop offset=".5" stop-color="{}"/><stop offset=".87" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient></defs>"##,
        lit(look.color, -6),
        lit(look.color, 40),
        lit(look.color, 20),
        lit(look.color, 32),
        lit(look.color, -10),
    );
    let edge = lit(look.color, 84);
    // The antenna, the knobs on the other side and the key for sending.
    let (long, thick) = look.antenna;
    let long = long.min(top - 14.0);
    let side = |from_left: f32| match look.right {
        true => 200.0 - from_left,
        false => from_left,
    };
    if !is_for_cars {
        let mast = side(left + 24.0);
        pen.block(
            mast - thick / 2.0,
            top - long,
            thick,
            long + 8.0,
            thick / 2.0,
            "url(#b)",
            &edge,
        );
        pen.block(mast - 13.0, top - 20.0, 26.0, 26.0, 4.0, "url(#b)", &edge);
        pen.block(
            left - 6.0,
            top + 56.0,
            9.0,
            62.0,
            4.0,
            &lit(look.color, 6),
            &edge,
        );
    }
    for i in 0..look.knobs {
        let at = side(left + width - 26.0 - i as f32 * 32.0);
        let (w, h) = if i == 0 { (28.0, 24.0) } else { (20.0, 16.0) };
        pen.block(at - w / 2.0, top - h + 4.0, w, h, 5.0, "url(#b)", &edge);
    }
    pen.block(left, top, width, height, round, "url(#b)", &edge);
    if let Some(rim) = look.rim {
        pen.block(
            left + 5.0,
            top + 5.0,
            width - 10.0,
            height - 10.0,
            round - 3.0,
            "none",
            &lit(rim, 0),
        );
    }
    let (x, w) = (left + 15.0, width - 30.0);
    let high_of = |part: &Part| match part {
        Screen(h, _) | Holes(h) | Slots(h) | Space(h) => *h,
        Bar(_) | Pair => 16.0,
        Cross => 46.0,
        Keys(_, rows) => *rows as f32 * 19.0 - 4.0,
    };
    let used: f32 = look.parts.iter().map(high_of).sum();
    let gap = (height - 28.0 - used) / (look.parts.len() - 1).max(1) as f32;
    // What does not fit is made a little smaller, and what is left over stays below.
    let gap = gap.clamp(5.0, 16.0);
    let mut y = top + 16.0;
    let key = lit(look.color, 52);
    let dark = lit(look.color, -26);
    for part in look.parts {
        let h = high_of(part);
        match *part {
            Screen(_, ink) => {
                let (paper, letters) = match ink {
                    Ink::Blue => ("#8cc2ec", "#0f2233"),
                    Ink::Orange => ("#e9a24a", "#33200a"),
                    Ink::Gray => ("#b4c0ae", "#22281f"),
                    Ink::Green => ("#a6cf7c", "#1d2b10"),
                    Ink::Color => ("#0c1420", "#f2f5f8"),
                };
                pen.block(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 5.0, "#0a0b0c", &edge);
                pen.block(x, y, w, h, 2.5, paper, "none");
                let size = (w / 7.4).min(h * 0.27);
                let mut lines = vec![(0.22, "145.500"), (0.6, "437.800")];
                if ink == Ink::Color {
                    pen.block(x, y, w, h * 0.12, 1.0, "#27649b", "none");
                    if h > 70.0 {
                        pen.block(x, y + h * 0.88, w, h * 0.12, 1.0, "#1d2b3d", "none");
                    }
                    pen.block(x + w - 13.0, y + h * 0.28, 7.0, 7.0, 3.5, "#4caf62", "none");
                    pen.block(x + w - 13.0, y + h * 0.64, 7.0, 7.0, 3.5, "#e8a13a", "none");
                }
                if h < 50.0 {
                    lines.truncate(1);
                }
                for (down, text) in lines {
                    digits(&mut pen.0, text, (x + 7.0, y + h * down), size, letters);
                }
            }
            Bar(color) => pen.block(x + 6.0, y, w - 12.0, h, 5.0, &lit(color, 0), "none"),
            Pair => {
                let half = (w - 8.0) / 2.0;
                pen.block(x, y, half, h, 5.0, &key, &edge);
                pen.block(x + half + 8.0, y, half, h, 5.0, &key, &edge);
            }
            Cross => {
                let middle = x + w / 2.0;
                for (at, down) in [
                    (x, 0.0),
                    (x + w - 24.0, 0.0),
                    (x, 30.0),
                    (x + w - 24.0, 30.0),
                ] {
                    pen.block(at, y + down, 24.0, 15.0, 5.0, &key, &edge);
                }
                pen.block(middle - 19.0, y + 2.0, 38.0, 42.0, 14.0, &key, &edge);
                pen.block(middle - 8.0, y + 15.0, 16.0, 16.0, 7.0, &dark, "none");
            }
            Keys(columns, rows) => {
                let step = w / columns as f32;
                for row in 0..rows {
                    for column in 0..columns {
                        let (kx, ky) = (x + step * column as f32, y + 19.0 * row as f32);
                        pen.block(kx + 1.5, ky, step - 3.0, 15.0, 4.0, &key, &edge);
                        pen.block(
                            kx + step / 2.0 - 3.0,
                            ky + 5.5,
                            6.0,
                            4.0,
                            1.0,
                            "#dfe1e4",
                            "none",
                        );
                    }
                }
            }
            Slots(_) => {
                for i in 0..(h / 7.4) as usize {
                    pen.block(
                        x + 10.0,
                        y + 7.4 * i as f32,
                        w - 20.0,
                        3.4,
                        1.7,
                        &dark,
                        "none",
                    );
                }
            }
            Holes(_) => {
                let columns = (w / 8.5) as usize;
                let from = x + (w - (columns - 1) as f32 * 8.5) / 2.0;
                for row in 0..(h / 8.5) as usize {
                    for column in 0..columns {
                        let at = from + 8.5 * column as f32 - 2.1;
                        pen.block(at, y + 8.5 * row as f32, 4.2, 4.2, 2.1, &dark, "none");
                    }
                }
            }
            Space(_) => {}
        }
        y += h + gap;
    }
    pen.0.push_str("</svg>");
    (place, pen.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_model_by_a_part_of_its_name() {
        assert_eq!(models_like("ft60r"), ["Yaesu FT-60R", ANOTHER]);
        assert_eq!(models_like("ysu"), [ANOTHER]);
        assert!(models_like("kenwood d75").contains(&"Kenwood TH-D75E"));
        assert_eq!(models_like(""), kinds());
        assert!(kinds().len() > 300);
        for (family, all) in PROGRAMMED {
            assert!(all.iter().all(|k| kinds().contains(k)), "{family:?}");
        }
        assert!(
            Family::ALL
                .iter()
                .all(|f| PROGRAMMED.iter().any(|p| p.0 == *f))
        );
    }

    #[test]
    fn every_model_is_there_once_and_has_a_drawing() {
        let all = kinds();
        assert!(all.windows(2).all(|two| two[0] != two[1]));
        assert_eq!(all.last(), Some(&ANOTHER));
        for (look, _) in MODELS {
            let place = MODELS
                .iter()
                .position(|m| std::ptr::eq(&m.0, look))
                .unwrap();
            let svg = drawing(MODELS[place].1[0], 200).1;
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>") && !svg.contains("NaN"));
        }
    }
}
