// SPDX-License-Identifier: MPL-2.0

//! The families of radios. Those of one family have the same memory and talk the same way over the cable.

use std::ops::Range;

use crate::channel::{Channel, Tone};
use crate::settings::Setting;
use crate::yaesu::Hand;
use crate::{
    alinco, at778, at5888, at5888iii, bcm220, bf888s, bft1, bft8, bj9900, btech, d9000, djg7,
    dr735, fd268, ft4, ft50, ft90, ft1500, ft2800, ft2900, ft7100, ft8000, ft8100, ft8800, h777v4,
    ha1, hguv98, icold, icom, jc8810, kenwood, kenwood_old, kguv920, kguvd1p, kyd, leixen, lt725,
    m6, ma1, program, puxing, px888k, r2, rb15, rh5pro, rt1, rt21, rt87, rt98, rt880g, t18, tdh,
    tdm11, tdq8a, termn, tguv2p, th9800, thd74, thk20, thuv3r, tk11, tk270, tk280, tk760g, tk3140,
    tk8102, uv3r, uv5r, uv17, uv17pro, uv50x3, uv58plus, uv88, uv5118, uv8000, uvb5, uvf8d, uvk5,
    uvl15w, v6, v8plus, vx, vx1, vx7, vx8, vx150, wouxun, x3plus, yaesu,
};

/// Makes the list of families, each with the place where its facts are.
macro_rules! families {
    ($($(#[$about:meta])* $name:ident => $facts:path,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
        pub enum Family {
            $($(#[$about])* $name,)*
        }

        impl Family {
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            pub(crate) fn facts(self) -> &'static Facts {
                match self {
                    $(Self::$name => &$facts,)*
                }
            }
        }
    };
}

families! {
    /// Baofeng UV-5R and its many names.
    #[default]
    Uv5r => uv5r::UV5R,
    /// Quansheng UV-K5 and UV-K6.
    UvK5 => uvk5::FACTS,
    /// Quansheng UV-K1.
    UvK1 => uvk5::UVK1,
    /// Quansheng UV-K5 with the program F4HWN 4.
    UvK5F4hwn => uvk5::F4HWN,
    /// Quansheng UV-K1 or UV-K5 V3 with the program F4HWN 6 or 7.
    UvK1F4hwn => uvk5::F4HWN_WIDE,
    /// Quansheng UV-K5 V3 with the program Dondji.
    UvK5Dondji => uvk5::DONDJI,
    /// Baofeng BF-888S.
    Bf888s => bf888s::FACTS,
    /// Baofeng BF-T1.
    BfT1 => bft1::FACTS,
    /// Baofeng UV-B5 and UV-B6.
    UvB5 => uvb5::FACTS,
    /// Baofeng UV-3R.
    Uv3r => uv3r::UV3R,
    /// TYT TH-350, for three bands.
    Th350 => uvb5::TH350,
    /// TYT TH-350 as it is sold in America.
    Th350Us => uvb5::TH350_US,
    /// Baofeng UV-82.
    Uv82 => uv5r::UV82,
    /// Baofeng UV-82HP.
    Uv82hp => uv5r::UV82HP,
    /// Baofeng BF-F8HP.
    BfF8hp => uv5r::BFF8HP,
    /// Baofeng UV-9R and others that stand water.
    Uv9r => uv5r::UV9R,
    /// Baofeng BF-A58S and others that stand water, with two powers.
    BfA58s => uv5r::BFA58S,
    /// Baofeng 5RX.
    Bf5rx => uv5r::BF5RX,
    /// Baofeng UV-5RX3.
    Uv5rx3 => uv5r::UV5RX3,
    /// Baofeng UV-82X3.
    Uv82x3 => uv5r::UV82X3,
    /// Baofeng UV-5G Pro.
    Uv5gPro => uv5r::UV5G_PRO,
    /// Baofeng F-11.
    F11 => uv5r::F11,
    /// Radioddity UV-5G.
    Uv5g => uv5r::UV5G,
    /// Baojie BJ-UV55.
    BjUv55 => uv5r::BJ_UV55,
    /// Baofeng UV-6.
    Uv6 => uv5r::UV6,
    /// Baofeng UV-6R.
    Uv6r => uv5r::UV6R,
    /// BTECH UV-5X3.
    Uv5x3 => uv5r::UV5X3,
    /// MTC UV-5R-3.
    Uv5r3 => uv5r::UV5R3,
    /// BTECH GMRS-V1.
    GmrsV1 => uv5r::GMRS_V1,
    /// BTECH GMRS-V2 and MURS-V2.
    GmrsV2 => uv5r::GMRS_V2,
    /// BTECH MURS-V1.
    MursV1 => uv5r::MURS_V1,
    /// Baofeng UV-17 Pro.
    Uv17Pro => uv17pro::UV17PRO,
    /// Baofeng UV-5RM, UV-5RH and others with the airplanes.
    Uv5rm => uv17pro::UV5RM,
    /// Baofeng UV-17 Pro GPS, UV-32 and others with satellite positions.
    Uv17ProGps => uv17pro::UV17PRO_GPS,
    /// Baofeng UV-5RM Plus.
    Uv5rmPlus => uv17pro::UV5RM_PLUS,
    /// Baofeng 5RH Pro, UV-5RH Pro and the UV-5RM Plus with the later program.
    Rh5Pro => rh5pro::RH5_PRO,
    /// Baofeng UV-5RM Pro.
    Uv5rmPro => rh5pro::UV5RM_PRO,
    /// Yaesu FT-4XR.
    Ft4xr => ft4::FT4XR,
    /// Yaesu FT-4XE.
    Ft4xe => ft4::FT4XE,
    /// Yaesu FT-4VR.
    Ft4vr => ft4::FT4VR,
    /// Yaesu FT-65R.
    Ft65r => ft4::FT65R,
    /// Yaesu FT-65E.
    Ft65e => ft4::FT65E,
    /// Yaesu FT-25R.
    Ft25r => ft4::FT25R,
    /// Icom IC-V80.
    IcV80 => icom::IC_V80,
    /// Icom IC-T70.
    IcT70 => icom::IC_T70,
    /// Icom IC-2300H.
    Ic2300 => icom::IC_2300,
    /// Icom IC-2200H.
    Ic2200 => icom::IC_2200,
    /// Icom IC-2730A.
    Ic2730 => icom::IC_2730,
    /// Icom IC-2730E.
    Ic2730e => icom::IC_2730E,
    /// Icom IC-2720H.
    Ic2720 => icom::IC_2720,
    /// Icom IC-2820H.
    Ic2820 => icom::IC_2820,
    /// Icom ID-31A.
    Id31 => icom::ID_31,
    /// Icom ID-51.
    Id51 => icom::ID_51,
    /// Icom ID-51 Plus.
    Id51Plus => icom::ID_51_PLUS,
    /// Icom ID-51 Plus2.
    Id51Plus2 => icom::ID_51_PLUS2,
    /// Icom ID-880H.
    Id880 => icom::ID_880,
    /// Icom ID-80H.
    Id80 => icom::ID_80,
    /// Icom ID-4100.
    Id4100 => icom::ID_4100,
    /// Icom ID-5100.
    Id5100 => icom::ID_5100,
    /// Icom IC-V86.
    IcV86 => icom::IC_V86,
    /// Icom IC-T10.
    IcT10 => icom::IC_T10,
    /// Icom IC-T7H.
    IcT7h => icold::IC_T7H,
    /// Icom IC-T8A.
    IcT8a => icold::IC_T8A,
    /// Icom IC-Q7A.
    IcQ7 => icold::IC_Q7,
    /// Icom IC-W32A.
    IcW32a => icold::IC_W32A,
    /// Icom IC-W32E.
    IcW32e => icold::IC_W32E,
    /// Icom IC-2100H.
    Ic2100 => icold::IC_2100,
    /// Icom IC-208H.
    Ic208 => icold::IC_208,
    /// Icom IC-P7.
    IcP7 => icold::IC_P7,
    /// Icom ID-800H.
    Id800 => icold::ID_800,
    /// Icom IC-E90.
    IcE90 => icold::IC_E90,
    /// Icom IC-V82.
    IcV82 => icom::IC_V82,
    /// Icom IC-U82.
    IcU82 => icom::IC_U82,
    /// BTECH UV-2501 and UV-5001.
    Uv2501 => btech::UV2501,
    /// BTECH UV-2501+220.
    Uv2501220 => btech::UV2501_220,
    /// WACCOM MINI-8900.
    Mini8900 => btech::MINI8900,
    /// QYT KT-UV980.
    KtUv980 => btech::KTUV980,
    /// QYT KT8900 and those built alike.
    Kt8900 => btech::KT8900,
    /// QYT KT8900R.
    Kt8900r => btech::KT8900R,
    /// BTECH UV-25X2 and UV-50X2.
    Uv25x2 => btech::UV25X2,
    /// BTECH UV-25X4.
    Uv25x4 => btech::UV25X4,
    /// QYT KT7900D.
    Kt7900d => btech::KT7900D,
    /// QYT KT8900D.
    Kt8900d => btech::KT8900D,
    /// QYT KT5800 and KT980 Plus.
    Kt5800 => btech::KT5800,
    /// QYT KT-8R.
    Kt8r => btech::KT8R,
    /// QYT KT-WP12 and Anysecu WP-9900.
    KtWp12 => btech::KTWP12,
    /// QYT KT-5000.
    Kt5000 => btech::KT5000,
    /// TYT TH-9000D for 2 m, also as Luiton LT-580 and Retevis RT9000D.
    Th9000d144 => at5888::TH9000_144,
    /// TYT TH-9000D for 1.25 m.
    Th9000d220 => at5888::TH9000_220,
    /// TYT TH-9000D for 70 cm.
    Th9000d440 => at5888::TH9000_440,
    /// Retevis RT9000D for 66 to 88 MHz.
    Rt9000d66 => at5888::RT9000D_66,
    /// TYT TH-UVF1.
    ThUvf1 => r2::UVF1,
    /// TYT TH-UV3R.
    ThUv3r => thuv3r::UV3R,
    /// TYT TH-UV3R-25.
    ThUv3r25 => thuv3r::UV3R_25,
    /// TYT TH-UV8000.
    ThUv8000 => uv8000::UV8000,
    /// TYT TH-UVF8D.
    ThUvf8d => uvf8d::UVF8D,
    /// AnyTone AT-5888UV, a car radio with 750 channels.
    At5888uv => at5888::AT5888UV,
    /// Intek HR-2040, the same radio under another name.
    Hr2040 => at5888::HR2040,
    /// Polmar DB-50M, the same radio under another name.
    Db50m => at5888::DB50M,
    /// Powerwerx DB-750X, the same radio under another name.
    Db750x => at5888::DB750X,
    /// AnyTone AT-778UV.
    At778uv => at778::AT778UV,
    /// Retevis RT95.
    Rt95 => at778::RT95,
    /// CRT Micron UV.
    MicronUv => at778::MICRON_UV,
    /// Midland DBR2500.
    Dbr2500 => at778::DBR2500,
    /// Yedro YC-M04VUS.
    YcM04vus => at778::YCM04VUS,
    /// AnyTone AT-778UV that can send when someone speaks.
    At778uvVox => at778::AT778UV_VOX,
    /// Retevis RT95 that can send when someone speaks.
    Rt95Vox => at778::RT95_VOX,
    /// CRT Micron UV V2.
    MicronUvV2 => at778::MICRON_UV_V2,
    /// Yaesu FT-60.
    Ft60 => yaesu::FT60,
    /// Yaesu VX-6.
    Vx6 => vx::VX6,
    /// Yaesu VX-3.
    Vx3 => vx::VX3,
    /// Yaesu FT-50.
    Ft50 => ft50::FT50,
    /// Yaesu FT-90, a car radio for 2 m and 70 cm.
    Ft90 => ft90::FT90,
    /// Yaesu FT-2800M, a car radio for 2 m.
    Ft2800 => ft2800::FT2800,
    /// Yaesu FT-2900 and FT-1900, car radios for 2 m.
    Ft2900 => ft2900::FT2900,
    /// Yaesu FT-1500M, a car radio for 2 m.
    Ft1500 => ft1500::FT1500,
    /// Yaesu VX-2.
    Vx2 => vx::VX2,
    /// Yaesu VX-7.
    Vx7 => vx7::VX7,
    /// Yaesu VX-5.
    Vx5 => vx7::VX5,
    /// Yaesu FT-70D.
    Ft70d => vx8::FT70D,
    /// Yaesu FT-1D.
    Ft1d => vx8::FT1D,
    /// Yaesu FT2D.
    Ft2d => vx8::FT2D,
    /// Yaesu FT2D with the later program.
    Ft2dLater => vx8::FT2D_LATER,
    /// Yaesu FT3D.
    Ft3d => vx8::FT3D,
    /// Yaesu FT5D.
    Ft5d => vx8::FT5D,
    /// Baofeng UV-17, not the UV-17 Pro.
    Uv17 => uv17::UV17,
    /// Baofeng UV-13 Pro.
    Uv13Pro => uv17::UV13PRO,
    /// Radtel RT-620.
    Rt620 => uv17::RT620,
    /// Radioddity GA-510 of the second kind.
    Ga510Later => uv17::GA510_LATER,
    /// Yaesu FT-8100.
    Ft8100 => ft8100::FT8100,
    /// Puxing PX-777.
    Px777 => puxing::PX777,
    /// Puxing PX-2R.
    Px2r => puxing::PX2R,
    /// Alinco DR-135.
    Dr135 => alinco::DR135,
    /// Alinco DR-235.
    Dr235 => alinco::DR235,
    /// Alinco DR-435.
    Dr435 => alinco::DR435,
    /// Alinco DR-03.
    Dr03 => alinco::DR03,
    /// Alinco DR-06.
    Dr06 => alinco::DR06,
    /// Alinco DJ-596.
    Dj596 => alinco::DJ596,
    /// Alinco DJ-175.
    Dj175 => alinco::DJ175,
    /// Jetstream JT220M.
    Jt220m => alinco::JT220M,
    /// Alinco DJ-G7EG.
    DjG7eg => djg7::DJG7EG,
    /// Alinco DJ-G7T.
    DjG7t => djg7::DJG7T,
    /// Luiton LT-725UV.
    Lt725uv => lt725::LT725UV,
    /// Baojie BJ-218, also sold by Zastone and Hesenate.
    Bj218 => lt725::BJ218,
    /// Baojie BJ-318.
    Bj318 => lt725::BJ318,
    /// Weierwei VEV-V8 Plus.
    V8Plus => v8plus::V8PLUS,
    /// Weierwei VEV-V6.
    V6 => v6::V6,
    /// KSUN M6.
    M6 => m6::M6,
    /// KYD NC-630A and Plant-Tours MT-700.
    Nc630a => kyd::NC630A,
    /// KYD IP-620.
    Ip620 => kyd::IP620,
    /// Zastone ZT-D9000.
    D9000 => d9000::D9000,
    /// Feidaxin FD-268A, FD-288A, FD-150A and FD-160A.
    Fd268a => fd268::FD268A,
    /// Feidaxin FD-268B, FD-288B, FD-450A and FD-460A.
    Fd268b => fd268::FD268B,
    /// Feidaxin FD-460UH.
    Fd460uh => fd268::FD460UH,
    /// Baojie BJ-9900.
    Bj9900 => bj9900::BJ9900,
    /// Yaesu VX-150.
    Vx150 => vx150::VX150,
    /// Yaesu VX-1.
    Vx1 => vx1::VX1,
    /// Yaesu FT-8000 for the car.
    Ft8000 => ft8000::FT8000,
    /// Yaesu FT-7100M for the car.
    Ft7100 => ft7100::FT7100,
    /// Yaesu VX-170.
    Vx170 => yaesu::VX170,
    /// Yaesu VX-177.
    Vx177 => yaesu::VX177,
    /// Yaesu FT-1802M.
    Ft1802 => vx::FT1802,
    /// Yaesu FTM-3200D.
    Ftm3200d => vx8::FTM3200D,
    /// Yaesu FTM-7250D.
    Ftm7250d => vx8::FTM7250D,
    /// Kenwood TM-D710.
    TmD710 => kenwood::TMD710,
    /// Kenwood TM-V71.
    TmV71 => kenwood::TMV71,
    /// Kenwood TH-D72.
    ThD72 => kenwood::THD72,
    /// Kenwood TH-F6.
    ThF6 => kenwood::THF6,
    /// Kenwood TH-F7.
    ThF7 => kenwood::THF7,
    /// Kenwood TH-K2.
    ThK2 => kenwood::THK2,
    /// Kenwood TM-271.
    Tm271 => kenwood::TM271,
    /// Kenwood TM-281.
    Tm281 => kenwood::TM281,
    /// Kenwood TM-471.
    Tm471 => kenwood::TM471,
    /// Kenwood TH-G71.
    ThG71 => kenwood_old::THG71,
    /// Kenwood TH-D7 and TH-D7G.
    ThD7 => kenwood_old::THD7,
    /// Kenwood TM-D700.
    TmD700 => kenwood_old::TMD700,
    /// Kenwood TM-G707.
    TmG707 => kenwood_old::TMG707,
    /// Kenwood TM-V7.
    TmV7 => kenwood_old::TMV7,
    /// Kenwood TH-D74.
    ThD74 => thd74::THD74,
    /// Kenwood TH-D75.
    ThD75 => thd74::THD75,
    /// Kenwood TH-K20.
    ThK20 => thk20::THK20,
    /// Retevis RT1.
    Rt1 => rt1::RT1,
    /// Retevis RT23.
    Rt23 => rt1::RT23,
    /// Retevis RT26.
    Rt26 => rt1::RT26,
    /// Retevis RT87.
    Rt87 => rt87::RT87,
    /// Alinco DR-735T.
    Dr735 => dr735::DR735,
    /// TDXone TD-Q8A.
    TdQ8a => tdq8a::TDQ8A,
    /// Boristone BR-3.
    Br3 => tdq8a::BR3,
    /// Lanchonlh HG-UV98.
    HgUv98 => hguv98::HGUV98,
    /// Boblov X3Plus.
    X3Plus => x3plus::X3PLUS,
    /// Quansheng TG-UV2+.
    TgUv2p => tguv2p::TGUV2P,
    /// Kenwood TK-260.
    Tk260 => tk270::TK260,
    /// Kenwood TK-270.
    Tk270 => tk270::TK270,
    /// Kenwood TK-272.
    Tk272 => tk270::TK272,
    /// Kenwood TK-278.
    Tk278 => tk270::TK278,
    /// Kenwood TK-360.
    Tk360 => tk270::TK360,
    /// Kenwood TK-370.
    Tk370 => tk270::TK370,
    /// Kenwood TK-372.
    Tk372 => tk270::TK372,
    /// Kenwood TK-378.
    Tk378 => tk270::TK378,
    /// Kenwood TK-760.
    Tk760 => tk270::TK760,
    /// Kenwood TK-762.
    Tk762 => tk270::TK762,
    /// Kenwood TK-768.
    Tk768 => tk270::TK768,
    /// Kenwood TK-860.
    Tk860 => tk270::TK860,
    /// Kenwood TK-862.
    Tk862 => tk270::TK862,
    /// Kenwood TK-868.
    Tk868 => tk270::TK868,
    /// Kenwood TK-260G.
    Tk260g => tk760g::TK260G,
    /// Kenwood TK-270G.
    Tk270g => tk760g::TK270G,
    /// Kenwood TK-272G.
    Tk272g => tk760g::TK272G,
    /// Kenwood TK-278G.
    Tk278g => tk760g::TK278G,
    /// Kenwood TK-360G.
    Tk360g => tk760g::TK360G,
    /// Kenwood TK-370G.
    Tk370g => tk760g::TK370G,
    /// Kenwood TK-372G.
    Tk372g => tk760g::TK372G,
    /// Kenwood TK-378G.
    Tk378g => tk760g::TK378G,
    /// Kenwood TK-388G.
    Tk388g => tk760g::TK388G,
    /// Kenwood TK-760G.
    Tk760g => tk760g::TK760G,
    /// Kenwood TK-762G.
    Tk762g => tk760g::TK762G,
    /// Kenwood TK-768G.
    Tk768g => tk760g::TK768G,
    /// Kenwood TK-860G.
    Tk860g => tk760g::TK860G,
    /// Kenwood TK-862G.
    Tk862g => tk760g::TK862G,
    /// Kenwood TK-868G.
    Tk868g => tk760g::TK868G,
    /// Kenwood TK-280.
    Tk280 => tk280::TK280,
    /// Kenwood TK-380.
    Tk380 => tk280::TK380,
    /// Kenwood TK-780.
    Tk780 => tk280::TK780,
    /// Kenwood TK-880.
    Tk880 => tk280::TK880,
    /// Kenwood TK-2140K.
    Tk2140k => tk3140::TK2140K,
    /// Kenwood TK-3140K.
    Tk3140k => tk3140::TK3140K,
    /// Kenwood TK-3140K2.
    Tk3140k2 => tk3140::TK3140K2,
    /// Kenwood TK-3140K3.
    Tk3140k3 => tk3140::TK3140K3,
    /// Kenwood TK-7102.
    Tk7102 => tk8102::TK7102,
    /// Kenwood TK-8102.
    Tk8102 => tk8102::TK8102,
    /// Kenwood TK-7108.
    Tk7108 => tk8102::TK7108,
    /// Kenwood TK-8108.
    Tk8108 => tk8102::TK8108,
    /// Wouxun KG-UV920P-A.
    KgUv920 => kguv920::KGUV920,
    /// BridgeCom BCM-220.
    Bcm220 => bcm220::BCM220,
    /// Quansheng TK11.
    Tk11 => tk11::TK11,
    /// Retevis RT98, also the AnyTone AT-779.
    Rt98 => rt98::RT98,
    /// Ruyage UV58 Plus, also the Radtel RT-890.
    Uv58Plus => uv58plus::UV58PLUS,
    /// Radtel RT-880G.
    Rt880g => rt880g::RT880G,
    /// BTECH UV-50X3, a radio for the car with two sides.
    Uv50x3 => uv50x3::UV50X3,
    /// Abbree AR-518, also the Iradio UV-5118.
    Ar518 => uv5118::AR518,
    /// Puxing PX-888K.
    Px888k => px888k::PX888K,
    /// TIDRADIO TD-M11 with 22 channels.
    TdM11 => tdm11::TDM11_22,
    /// TIDRADIO TD-M11 with 16 channels.
    TdM11Small => tdm11::TDM11_16,
    /// AnyTone TERMN-8R, a handheld that is spoken to like the AnyTone radios for the car.
    Termn8r => termn::TERMN8R,
    /// AnyTone OBLTR-8R, the same radio with other bands to listen to.
    Obltr8r => termn::OBLTR8R,
    /// AnyTone 5888UVIII, a later radio for the car with three bands.
    At5888uv3 => at5888iii::AT5888UV3,
    /// AnyTone AT-5189, a radio for the car on the 4 m band.
    At5189 => termn::AT5189,
    /// Leixen VV-898 and LUITON LT-898UV.
    Vv898 => leixen::VV898,
    /// Jetstream JT270M.
    Jt270m => leixen::JT270M,
    /// Leixen VV-898S and VV-898E.
    Vv898s => leixen::VV898S,
    /// The later Leixen VV-898S and VV-898E with two lists, and the Jetstream JT270MH.
    Vv898sTwin => leixen::VV898S_TWIN,
    /// TYT TH-9800.
    Th9800 => th9800::TH9800,
    /// TYT TH-7800.
    Th7800 => th9800::TH7800,
    /// Retevis MA1.
    Ma1 => ma1::MA1,
    /// Yaesu FT-8800.
    Ft8800 => ft8800::FT8800,
    /// Yaesu FT-8900.
    Ft8900 => ft8800::FT8900,
    /// Yaesu VX-8R.
    Vx8r => vx8::VX8R,
    /// Yaesu VX-8DR.
    Vx8dr => vx8::VX8DR,
    /// Yaesu VX-8GE and VX-8GR.
    Vx8ge => vx8::VX8GE,
    /// Yaesu FT-7800 and FT-7900.
    Ft7800 => yaesu::FT7800,
    /// Baofeng BF-F8HP Pro.
    BfF8hpPro => uv17pro::BFF8HP_PRO,
    /// Baofeng BF-K6.
    BfK6 => uv17pro::BFK6,
    /// Baofeng UV-5R Mini.
    Uv5rMini => uv17pro::UV5R_MINI,
    /// Baofeng GM-5RH and Radioddity UV-5G Plus.
    Gm5rh => uv17pro::GM5RH,
    /// Baofeng UV-5G Mini.
    Uv5gMini => uv17pro::UV5G_MINI,
    /// Baofeng UV-17R Plus and UV-21 Pro V2.
    Uv17rPlus => uv17pro::UV17R_PLUS,
    /// Baofeng UV-32 and UV-28 Plus.
    Uv32 => uv17pro::UV32,
    /// Baofeng BF-M4 and others with the memory of the BF-888S.
    Bf888sAlike => bf888s::ALIKE,
    /// Baofeng BF-1901, BF-1904.
    Bf1904 => bf888s::BF1904,
    /// Baofeng BF-1909.
    Bf1909 => bf888s::BF1909,
    /// Baofeng MP31.
    Mp31 => bf888s::MP31,
    /// Zartek ZA-758.
    Za758 => bf888s::ZA758,
    /// Radtel T18.
    T18 => t18::T18,
    /// Retevis H777H for FRS and PMR.
    H777h => t18::H777H,
    /// Retevis RB17 and RB617.
    Rb17 => t18::RB17,
    /// Retevis RB17V.
    Rb17v => t18::RB17V,
    /// Retevis RB19.
    Rb19 => t18::RB19,
    /// Retevis RB619.
    Rb619 => t18::RB619,
    /// Retevis RT22S.
    Rt22s => t18::RT22S,
    /// Retevis RB19P.
    Rb19p => t18::RB19P,
    /// Retevis RB29 and RB629.
    Rb29 => t18::RB29,
    /// Retevis RB87.
    Rb87 => t18::RB87,
    /// Retevis RT47.
    Rt47 => t18::RT47,
    /// Retevis RT47V.
    Rt47v => t18::RT47V,
    /// Retevis RT647.
    Rt647 => t18::RT647,
    /// Retevis RT68 and RT668.
    Rt68 => t18::RT68,
    /// Retevis RB75.
    Rb75 => t18::RB75,
    /// Retevis RB15.
    Rb15 => rb15::RB15,
    /// Retevis RB615.
    Rb615 => rb15::RB615,
    /// Retevis RT18.
    Rt18 => t18::RT18,
    /// Retevis RB85.
    Rb85 => t18::RB85,
    /// Retevis RT15.
    Rt15 => t18::RT15,
    /// Retevis RT20.
    Rt20 => t18::RT20,
    /// Baofeng BF-V8A.
    BfV8a => t18::BFV8A,
    /// BTECH FRS-B1.
    FrsB1 => t18::FRSB1,
    /// Baofeng BF-T20FRS.
    BfT20frs => t18::BFT20FRS,
    /// Retevis RB18 and RB618.
    Rb18 => t18::RB18,
    /// Retevis RB618.
    Rb618 => t18::RB618,
    /// Abbree AR-63.
    Ar63 => rt21::AR63,
    /// Retevis RB23.
    Rb23 => rt21::RB23,
    /// Retevis RB26.
    Rb26 => rt21::RB26,
    /// Retevis RB626.
    Rb626 => rt21::RB626,
    /// Retevis RB89.
    Rb89 => rt21::RB89,
    /// Retevis RB28B.
    Rb28b => rt21::RB28B,
    /// Retevis RB628B.
    Rb628b => rt21::RB628B,
    /// Retevis RT19.
    Rt19 => rt21::RT19,
    /// Retevis RT619.
    Rt619 => rt21::RT619,
    /// Retevis RT40B.
    Rt40b => rt21::RT40B,
    /// Retevis RT76.
    Rt76 => rt21::RT76,
    /// Retevis RT86.
    Rt86 => rt21::RT86,
    /// Retevis RT86A.
    Rt86a => rt21::RT86A,
    /// Retevis RT86S.
    Rt86s => rt21::RT86S,
    /// Retevis RT21.
    Rt21 => rt21::RT21,
    /// Retevis RT21V.
    Rt21v => rt21::RT21V,
    /// Retevis RT29 for 70 cm.
    Rt29 => rt21::RT29,
    /// Retevis RT29 for 2 m.
    Rt29v => rt21::RT29V,
    /// Retevis RB17A.
    Rb17a => rt21::RB17A,
    /// Retevis RB28.
    Rb28 => rt21::RB28,
    /// Retevis RB628.
    Rb628 => rt21::RB628,
    /// Retevis RB48.
    Rb48 => rt21::RB48,
    /// Retevis RB648.
    Rb648 => rt21::RB648,
    /// Retevis RT22 and its many names.
    Rt22 => rt21::RT22,
    /// Baofeng W31E.
    W31e => rt21::W31E,
    /// WLN KD-C1T.
    KdC1t => rt21::KDC1T,
    /// Baofeng BF-T8, BF-U9 and Arcshell AR-8.
    BfT8 => bft8::BFT8,
    /// Retevis RT16.
    Rt16 => bft8::RT16,
    /// Retevis RB27.
    Rb27 => bft8::RB27,
    /// Retevis RB27B.
    Rb27b => bft8::RB27B,
    /// Retevis RB27V.
    Rb27v => bft8::RB27V,
    /// Retevis RB627B.
    Rb627b => bft8::RB627B,
    /// BTECH FRS-A1.
    FrsA1 => bft8::FRSA1,
    /// Retevis H777 V4.
    H777v4 => h777v4::H777V4,
    /// Retevis RT21H.
    Rt21h => h777v4::RT21H,
    /// TIDRADIO TD-H8.
    TdH8 => tdh::TDH8,
    /// TIDRADIO TD-H8 of the third generation.
    TdH8G3 => tdh::TDH8_G3,
    /// TIDRADIO TD-H8 of the fourth generation.
    TdH8G4 => tdh::TDH8_G4,
    /// TIDRADIO TD-H9.
    TdH9 => tdh::TDH9,
    /// TIDRADIO TD-H3.
    TdH3 => tdh::TDH3,
    /// Radtel RT-730.
    Rt730 => tdh::RT730,
    /// Radtel RT-470.
    Rt470 => jc8810::RT470,
    /// Radtel RT-470L and Hiroyasu HI-8811.
    Rt470l => jc8810::RT470L,
    /// Radtel RT-470X.
    Rt470x => jc8810::RT470X,
    /// Radtel RT-630 and RT-495.
    Rt630 => jc8810::RT630,
    /// Anysecu UV-A37 and Abbree AR-730.
    UvA37 => jc8810::UVA37,
    /// Talkpod A36plus.
    A36plus => jc8810::A36PLUS,
    /// Radtel RT-900.
    Rt900 => jc8810::RT900,
    /// Radtel RT-910.
    Rt910 => jc8810::RT910,
    /// Radioddity GS-10B.
    Gs10b => jc8810::GS10B,
    /// Radtel RT-920.
    Rt920 => jc8810::RT920,
    /// Bajeton BJ7800.
    Bj7800 => jc8810::BJ7800,
    /// Radtel RT-490, the JC-8629 and their other names.
    Rt490 => jc8810::RT490,
    /// Radioddity GA-510 and TIDRADIO TD-H6.
    Ga510 => jc8810::GA510,
    /// Retevis RA85 and RA685.
    Ra85 => jc8810::RA85,
    /// Abbree AR-F5.
    ArF5 => jc8810::ARF5,
    /// SenhaiX 8800, Cignus XTR-5 and Anysecu AC-580.
    Shx8800 => jc8810::SHX8800,
    /// Radioddity GS-5B.
    Gs5b => jc8810::GS5B,
    /// TYT TH-UV88 and Retevis RT85.
    ThUv88 => uv88::UV88,
    /// Retevis RA89R.
    Ra89r => uv88::RA89R,
    /// TYT TH-UV98.
    ThUv98 => uv88::UV98,
    /// Retevis RA89.
    Ra89 => uv88::RA89,
    /// Retevis P2 and P62.
    P2 => uv88::P2,
    /// Explorer QRZ-1.
    Qrz1 => uv88::QRZ1,
    /// Radioddity R2, Retevis RT24 and H777S.
    R2 => r2::R2,
    /// Retevis RT24V.
    Rt24v => r2::RT24V,
    /// Retevis RT24, the newer one with a plug for USB-C.
    Rt24V2 => r2::RT24_V2,
    /// Retevis RB17P.
    Rb17p => r2::RB17P,
    /// TYT UVL-15W.
    Uvl15w => uvl15w::UVL15W,
    /// Retevis HA1UV.
    Ha1uv => ha1::HA1UV,
    /// Retevis HA2, also sold as Ailunce HA2.
    Ha2 => ha1::HA2,
    /// TYT TH-UVF8F.
    ThUvf8f => r2::UVF8F,
    /// Rugged RH5R-V2.
    Rh5rV2 => r2::RH5R_V2,
    /// Wouxun KG-UV8D.
    KgUv8d => wouxun::UV8D,
    /// Wouxun KG-UV8D Plus.
    KgUv8dPlus => wouxun::UV8D_PLUS,
    /// Wouxun KG-UV8E.
    KgUv8e => wouxun::UV8E,
    /// Wouxun KG-935G, KG-935G Plus, KG-935H and KG-UV8H.
    Kg935g => wouxun::KG935G,
    /// Wouxun KG-XS20G, KG-XS20G Plus and KG-XS20H.
    KgXs20g => wouxun::XS20G,
    /// Wouxun KG-WV50.
    KgWv50 => wouxun::WV50,
    /// Wouxun KG-UV96G.
    KgUv96g => wouxun::UV96G,
    /// Wouxun KG-UV9D Plus, KG-UV9K, KG-UV9PX, KG-UV9GX and KG-UV9G Pro.
    KgUv9d => wouxun::UV9D,
    /// Wouxun KG-UV980P, KG-1000G and KG-1000G Plus.
    KgUv980p => wouxun::UV980P,
    /// Wouxun KG-UVD1P, KG-UV2D and KG-UV3D.
    KgUvd1p => kguvd1p::UVD1P,
    /// Wouxun KG-UV6D and KG-UV6X.
    KgUv6 => kguvd1p::UV6,
    /// Wouxun KG-816 and KG-818.
    Kg816 => kguvd1p::KG816,
    /// Wouxun KG-805G.
    Kg805g => kguvd1p::KG805G,
}

/// What a family has.
pub(crate) struct Facts {
    pub maker: &'static str,
    pub model: &'static str,
    /// The numbers of the channels, as the radio shows them.
    pub numbers: Range<usize>,
    /// Letters in the name of a channel, 0 if they have none.
    pub letters: usize,
    /// What it receives, in Hz.
    pub bands: &'static [(u32, u32)],
    /// Whether it only knows multiples of 2.5 and 6.25 kHz.
    pub is_coarse: bool,
    /// Whether each channel has its own power.
    pub has_power: bool,
    /// Whether a channel can be kept from sending.
    pub can_only_listen: bool,
    /// Whether it counts the tones in a list, so that others are not possible.
    pub counts_tones: bool,
    pub size: usize,
    pub read: &'static [Range<usize>],
    /// Belongs to this one radio, such as its adjustment. Read, but never written.
    pub own: &'static [Range<usize>],
    pub settings: &'static [Setting],
    pub baud: u32,
    /// Bytes that are read at once.
    pub piece: usize,
    /// Bytes that are written at once.
    pub block: usize,
    pub layout: &'static dyn Layout,
    pub speech: Speech,
    /// Whether there is a power between high and low.
    pub has_middle: bool,
    pub has_small_letters: bool,
    /// What it is also called in the files of CHIRP.
    pub also: &'static [&'static str],
    /// Where its files have what the radio says it is.
    pub name: Named,
    /// Whether the law has set its frequencies, so that they may not be changed.
    pub is_fixed: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Named {
    /// Only in what CHIRP writes behind the memory.
    Nowhere,
    /// In the first eight bytes, with parts of the memory behind them that are not next to each other.
    First,
    /// Behind the memory.
    Last,
    /// In the memory itself, which begins with it.
    Inside,
}

/// How it talks over the cable.
pub(crate) enum Speech {
    /// With the first words that it may know, the most likely one first.
    Uv5r(&'static [&'static [u8; 7]]),
    /// With how the versions begin whose memory is known.
    UvK5(&'static [&'static str]),
    /// In frames, with the word that is its name.
    Uv88(&'static [u8; 4]),
    Wouxun(wouxun::Frames),
    /// Mixed with a byte of the program's choice. With the other speed at which it may answer.
    Seeded(u32),
    /// Over one wire, so that everything comes back. With how what it says about itself begins.
    Echoed(&'static [u8]),
    /// Like those over one wire, with what it may say that it is and its version.
    Plain(&'static [&'static str]),
    /// Sends and takes everything when a key on it is pressed.
    Copied(&'static yaesu::Copied),
    /// For the car, with the word that begins and what it may answer.
    Mobile(&'static btech::Mobile),
    /// Asked in frames that end with all of it folded into one byte.
    Leixen(&'static leixen::Kind),
    /// Blocks that the radio moves around, asked for by where they are now.
    Mapped(&'static uv17::Map),
    /// Asked for 16 bytes at a time in lines of text, after the name of the radio opened it.
    Asked(alinco::Asked),
    /// It talks like a Leixen, with another first word.
    Framed(&'static leixen::Hello),
    /// Asked 16 bytes at a time, in a memory with gaps.
    Paged,
    /// Frames in which every byte is shifted. Opened to be read or to be written, and it restarts after each.
    /// TYT UVL-15W.
    Shifted,
    /// Asked for one part of its memory after the other, in packets with a sum. Retevis HA1UV and HA2.
    Parted(&'static ha1::Kind),
    /// Lines between a 2 and a 3, rows with a sum.
    Bracketed,
    /// 16 bytes at a time with a sum, and it is told before rows come.
    Summed,
    /// One word opens it, and it never says what it is. The name is what older files have behind the memory.
    Luiton(&'static [u8]),
    /// The words of the Luiton without a first one, and the memory in another order. Baojie BJ-9900.
    Unasked,
    /// Asked in lines of text for one channel of 64 bytes at a time. Alinco DR-735T.
    Rowwise,
    /// Opened either to be read or to be written, in blocks with their sum. BridgeCom BCM-220.
    Either,
    /// The messages of the UV-K5 with longer addresses and pieces. Quansheng TK11.
    Wide,
    /// Opened by a word, answered with a byte counted from what it says, then every byte turned with a key.
    Keyed,
    /// Told in a line of text to be programmed, then blocks at a higher speed. It says this name.
    Programmed(&'static str),
    /// Asked for one channel at a time in lines of text.
    Lines(&'static kenwood::Lines),
    /// Asked piece by piece, with the letter A for yes.
    Tyt(&'static th9800::Tyt),
    /// Gives and takes its whole memory in one go.
    Icom(&'static icom::Cloned),
    Uv17Pro(uv17pro::Start),
    Words(program::Words),
}

/// Where the channels are in the memory. The numbers are those that the radio shows.
pub(crate) trait Layout: Sync {
    /// All bytes of a channel.
    fn places(&self, number: usize) -> Vec<Range<usize>>;
    /// `None` if the place is empty or holds something that is no channel.
    fn channel(&self, memory: &[u8], number: usize) -> Option<Channel>;
    /// Writes a channel, or empties its place.
    fn write(&self, memory: &mut [u8], number: usize, channel: Option<&Channel>);
    fn is_free(&self, memory: &[u8], number: usize) -> bool;
    /// Whether the radio has this tone.
    fn knows(&self, _: Tone) -> bool {
        true
    }
    /// Whether single channels can be left out of the scan.
    fn can_skip(&self) -> bool {
        true
    }
    /// Whether it can have all of this together.
    fn fits(&self, _: &Channel) -> Result<(), String> {
        Ok(())
    }
    /// Whether a channel may be in this place, where some places are only for some frequencies.
    fn takes(&self, _: usize, _: &Channel) -> Result<(), String> {
        Ok(())
    }
    /// Whether this radio may have the channel there, where its memory says what it is set up for.
    fn allows(&self, _: &[u8], _: usize, _: &Channel) -> Result<(), String> {
        Ok(())
    }
    /// Whether the radio always has a channel in this place.
    fn keeps(&self, _: usize) -> bool {
        false
    }
    /// How far behind the first place those for a frequency begin.
    fn behind(&self, _: u32) -> usize {
        0
    }
    /// The letters of its names. Empty if there are all.
    fn alphabet(&self) -> &'static [u8] {
        &[]
    }
    /// Bits of a channel in bytes that it shares with others.
    fn bits(&self, _: usize) -> Vec<(usize, u8)> {
        Vec::new()
    }
}

impl Family {
    pub(crate) fn layout(self) -> &'static dyn Layout {
        self.facts().layout
    }

    /// Such as "UV-5R".
    pub fn model(self) -> &'static str {
        self.facts().model
    }

    /// The numbers of the channels, as the radio shows them.
    pub fn numbers(self) -> Range<usize> {
        self.facts().numbers.clone()
    }

    /// Letters in the name of a channel, 0 if they have none.
    pub fn letters(self) -> usize {
        self.facts().letters
    }

    /// Whether each channel has its own power.
    pub fn has_power(self) -> bool {
        self.facts().has_power
    }

    /// What a person does on the radio, if it cannot be asked for its memory.
    pub fn by_hand(self) -> Option<Hand> {
        match self.facts().speech {
            Speech::Copied(how) => Some(how.hand),
            _ => None,
        }
    }

    /// What a person does on the radio before it listens to the cable, if it can be asked after that.
    pub fn ready(self) -> Option<&'static str> {
        match self {
            Self::DjG7eg | Self::DjG7t => Some(djg7::READY),
            Self::Bj9900 => Some(bj9900::READY),
            _ => None,
        }
    }

    /// Whether the radio says that it took what was written. Some only show it on their display.
    pub fn confirms(self) -> bool {
        !matches!(self.facts().speech, Speech::Copied(how) if how.is_unanswered())
    }

    /// Whether single channels can be left out of the scan.
    pub fn can_skip(self) -> bool {
        self.layout().can_skip()
    }

    /// Whether there is a power between high and low.
    pub fn has_middle(self) -> bool {
        self.facts().has_middle
    }

    /// Whether it talks like a UV-5R and has nearly the same memory.
    pub(crate) fn is_like_uv5r(self) -> bool {
        matches!(self.facts().speech, Speech::Uv5r(_))
    }

    /// Whether there are gaps in its memory, which are left out of its files.
    pub(crate) fn has_gaps(self) -> bool {
        matches!(self.facts().speech, Speech::Uv17Pro(_))
    }

    /// Whether the law has set its frequencies, so that they may not be changed.
    pub fn is_fixed(self) -> bool {
        self.facts().is_fixed
    }

    /// Whether a channel can be kept from sending.
    pub fn can_only_listen(self) -> bool {
        self.facts().can_only_listen
    }

    /// What stands in the empty field for the frequency to send on.
    pub fn empty_send(self) -> &'static str {
        match self.can_only_listen() {
            true => "Receives only",
            false => "433.500",
        }
    }

    pub fn settings(self) -> &'static [Setting] {
        self.facts().settings
    }

    /// Its bands, such as "136\u{2013}174, 400\u{2013}520 MHz".
    pub fn bands(self) -> String {
        let bands = self.facts().bands.iter();
        let bands =
            bands.map(|(a, b)| format!("{}\u{2013}{}", a / 1_000_000, b.div_ceil(1_000_000)));
        format!("{} MHz", bands.collect::<Vec<_>>().join(", "))
    }

    /// Whether the radio can be set to this frequency in Hz.
    pub fn possible(self, frequency: u32) -> Result<(), String> {
        let mhz = f64::from(frequency) / 1e6;
        let facts = self.facts();
        if !facts.bands.iter().any(|b| (b.0..=b.1).contains(&frequency)) {
            return Err(format!(
                "{mhz} MHz is outside of the radio, which has {}",
                self.bands()
            ));
        }
        if !facts.is_coarse && !frequency.is_multiple_of(10) {
            return Err(format!("{mhz} MHz is finer than the 10 Hz of the radio"));
        }
        if facts.is_coarse && !frequency.is_multiple_of(2500) && !frequency.is_multiple_of(6250) {
            return Err(format!(
                "{mhz} MHz does not fit the steps of the radio, 2.5 and 6.25 kHz"
            ));
        }
        Ok(())
    }

    /// The letters of a name that the radio can show.
    pub fn usual(self, name: &str) -> String {
        let fits = |c: &char| match self {
            Self::UvB5 => uvb5::LETTERS.contains(&(*c as u32 as u8)) && c.is_ascii(),
            _ if !self.layout().alphabet().is_empty() => self
                .layout()
                .alphabet()
                .iter()
                .any(|a| char::from(*a) == *c),
            _ => c.is_ascii_graphic() || *c == ' ',
        };
        let name = match self {
            _ if self.facts().has_small_letters => name.trim().to_string(),
            _ => name.trim().to_uppercase(),
        };
        let name: String = name.chars().filter(fits).take(self.letters()).collect();
        name.trim_end().into()
    }
}
