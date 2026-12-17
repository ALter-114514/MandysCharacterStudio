//! The complete protagonist models this build offers, in place of Lucia, plus a fixed catalogue
//! of clothing looks borrowed from other women. Lucia herself remains the roster's index 0.
//! `hc_cs_bailey_moore` is the separate high-detail clothing pack and must not be used as the
//! runtime model key. The catalogue stores only stable model keys and look indices. The decoded
//! `component:state` layers live in `catalog.rs`; runtime look addresses are never persisted
//! because the game rebuilds them on every launch.

#[rustfmt::skip]
pub const ALL: &[(&str, &str, u64, u8)] = &[
    ("mandy", "Mandy", 0x9546_0bfd_b390_7738, b'f'),
    ("vicki", "Vicki", 0x6307_3d1e_e4a0_783a, b'f'),
    ("bailey", "Bailey Moore", CS_BAILEY_MOORE, b'f'),
];

/// One selectable guest look. `source_key` is the game's 64-bit ped model key and
/// `source_look` is the model's ordinary wardrobe-look index.
pub struct GuestOutfit {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub source_key: u64,
    pub source_look: usize,
}

const VICKI: u64 = 0x6307_3d1e_e4a0_783a;
const MONALISA: u64 = 0x79e5_a547_7516_f1e9;
const ROXY: u64 = 0x607d_06da_3e30_8a2c;
const BAELUX: u64 = 0x83b2_f7d6_6155_d398;
const DELIGHTS: u64 = 0x33cd_4d3d_cc66_79eb;
const JOH: u64 = 0x69f1_f5f4_a11c_d225;
const NINE1NINE: u64 = 0x9a52_f709_478a_4594;
const SAN4SAN: u64 = 0x3394_26c6_c267_f239;
const KOLT: u64 = 0x3140_9ce6_2c25_0bde;
const KINGFISHERS_CROWD: u64 = 0xe042_58f0_c237_7648;
const GUARDIA: u64 = 0xd507_b1e6_ed90_a635;
const FINALCHAPTER: u64 = 0x1fbf_3726_a9b8_6031;
const HC_CS_LEXY_CAMPBELL: u64 = 0x1240_5622_3474_10c2;
const HC_CS_SELINA: u64 = 0x2363_6bfa_2fc8_d52c;
const HC_CS_MARTA_RUIZ: u64 = 0xf1ac_b928_6198_22f6;
const HC_CS_HOTELWOMAN: u64 = 0x6ea2_1c6f_2a62_8454;
const HC_CS_HAMMERLADY: u64 = 0xb9f5_ace7_f94c_6c88;
pub(crate) const CS_BAILEY_MOORE: u64 = 0xda23_469a_7cd6_714b;
pub(crate) const HC_CS_RITA: u64 = 0x6370_77d8_6a34_a78d;
pub(crate) const HC_CS_MARISSA_TERCIO: u64 = 0x1f09_ebc9_f83a_08e7;
pub(crate) const HC_CS_FIREWITCH: u64 = 0x65ea_14bd_2e7f_4dcb;
pub(crate) const HC_CS_DEBORA: u64 = 0x927e_6a48_48c6_a359;
pub(crate) const HC_CS_COURTNEY_MAYPOLE: u64 = 0xc3f4_70ff_cd6f_8cc8;
pub(crate) const HC_CS_BAILEY_MOORE: u64 = 0xa9d7_42b1_b941_8a6b;
const HC_CS_ALICIA: u64 = 0xba54_73b9_1ba2_e9f3;
const HC_CS_VANESSA: u64 = 0x3df6_59fb_dd5f_82e0;
const HC_CS_FARMER_WENDY: u64 = 0xbdba_4296_e329_3df0;
const HC_CS_JESS: u64 = 0xf46b_919b_5f00_d355;
const HC_CS_JANICE: u64 = 0x4724_448b_b07c_60ce;
const HC_SEXROBOT: u64 = 0x371c_965e_b13b_f9ec;
const HC_STRIPPER_DELIGHTS: u64 = 0x33cd_4d3d_cc66_79eb;
const HC_STRIPPER_JOH: u64 = 0x69f1_f5f4_a11c_d225;
const HC_STRIPPER_NINE1NINE: u64 = 0x9a52_f709_478a_4594;
const HC_SEXY_YOUNG_LATINOS: u64 = 0x9b02_db1d_4fcb_af98;

/// Pack/resource collection hash (lower-case joaat32 of the source directory) used by the
/// game's streaming native. Component-pack sources such as `hc_stripper_*` are not playable
/// ped models, so REQUEST_MODEL alone can never make their wardrobe outfits resident.
pub fn source_collection(key: u64) -> u32 {
    match key {
        0x6307_3d1e_e4a0_783a => 0x13EE_48C8, // cs_vicki
        0x79e5_a547_7516_f1e9 => 0x9CB9_BCC6, // cs_monalisa
        0x607d_06da_3e30_8a2c => 0xF5E7_B7FD, // cs_nastydimez_roxyrashad
        0x83b2_f7d6_6155_d398 => 0x0F45_E403, // cs_nastydimez_baelux
        0xda23_469a_7cd6_714b => 0x4536_621A, // cs_bailey_moore
        0x3394_26c6_c267_f239 => 0x0CC5_BC74, // g_f_m_san4san_00
        0x3140_9ce6_2c25_0bde => 0x45A2_5F4C, // g_f_m_koltandassoc_00
        0xe042_58f0_c237_7648 => 0x2195_6C97, // g_f_m_kingfishers_00
        0xd507_b1e6_ed90_a635 => 0x4036_9895, // g_f_m_guardia_00
        0x1fbf_3726_a9b8_6031 => 0x8D73_B96E, // g_f_m_finalchapter_00
        0x33cd_4d3d_cc66_79eb => 0xDEE0_22ED, // hc_stripper_delights
        0x69f1_f5f4_a11c_d225 => 0x2B6C_A5D6, // hc_stripper_joh
        0x9a52_f709_478a_4594 => 0x0C1F_8707, // hc_stripper_nine1nine
        0x9b02_db1d_4fcb_af98 => 0x8717_C773, // hc_sexy_young_latinos
        0x1240_5622_3474_10c2 => 0xFC17_1F4A, // hc_cs_lexy_campbell
        0x2363_6bfa_2fc8_d52c => 0xE0AB_0C02, // hc_cs_selina
        0xd866_6d2f_994a_7056 => 0xF21D_9CC4, // hc_cs_sandy
        0x6370_77d8_6a34_a78d => 0x21E2_C96C, // hc_cs_rita
        0x1f09_ebc9_f83a_08e7 => 0x67A3_E1DE, // hc_cs_marissa_tercio
        0xf1ac_b928_6198_22f6 => 0xE20D_5017, // hc_cs_marta_ruiz
        0x6ea2_1c6f_2a62_8454 => 0xE166_4257, // hc_cs_hotelwoman
        0xb9f5_ace7_f94c_6c88 => 0xC299_7F1C, // hc_cs_hammerlady
        0x65ea_14bd_2e7f_4dcb => 0x161A_4A42, // hc_cs_firewitch
        0x927e_6a48_48c6_a359 => 0xF89F_EFE3, // hc_cs_debora
        0xc3f4_70ff_cd6f_8cc8 => 0x498E_2844, // hc_cs_courtney_maypole
        HC_CS_BAILEY_MOORE => 0x6320_AD08,    // hc_cs_bailey_moore
        0xba54_73b9_1ba2_e9f3 => 0x67FE_D04A, // hc_cs_alicia
        0x3df6_59fb_dd5f_82e0 => 0xCF56_17BA, // hc_cs_vanessa
        0xbdba_4296_e329_3df0 => 0x81BF_4F5D, // hc_cs_farmer_wendy
        0xf46b_919b_5f00_d355 => 0xC985_85AA, // hc_cs_jess
        0x4724_448b_b07c_60ce => 0x3361_3D9C, // hc_cs_janice
        0x371c_965e_b13b_f9ec => 0x7638_386D, // hc_sexrobot
        _ => 0,
    }
}

/// The protagonist page advertises complete ped models only. High-detail `hc_*` component
/// packs are outfits and therefore must never be inserted into the model selector.
pub fn uses_catalog_identity(_id: &str) -> bool {
    false
}

/// The catalogue: 300 complete looks chosen for casual streetwear, swimwear, clubwear, stage
/// outfits, evening/luxury looks and distinctive female pedestrian styles. The newest 150 use
/// named female story characters, dancers and special crowd models; every added look has both an
/// upper and a lower garment, or a complete dress/full-body outfit. Male models are not mixed in.
/// Source model keys are MurmurHash3 x64_128 low halves of the lower-case model names; this was
/// cross-checked against the confirmed `cs_vicki` key before adding the three club models.
macro_rules! define_guest_outfits {
    ($($special:tt)*) => {
        #[rustfmt::skip]
        pub const GUEST_OUTFITS: &[GuestOutfit] = &[
    GuestOutfit { id: "vicki-street-01", label: "牛仔短裤 + 短款背心", category: "Vicki", source_key: VICKI, source_look: 0 },
    GuestOutfit { id: "vicki-street-02", label: "牛仔短裤 + 修身背心", category: "Vicki", source_key: VICKI, source_look: 1 },
    GuestOutfit { id: "vicki-street-03", label: "牛仔短裤 + 休闲背心", category: "Vicki", source_key: VICKI, source_look: 2 },
    GuestOutfit { id: "vicki-street-04", label: "牛仔裤 + 休闲背心", category: "Vicki", source_key: VICKI, source_look: 3 },
    GuestOutfit { id: "vicki-street-05", label: "牛仔短裤 + 背心衬衫", category: "Vicki", source_key: VICKI, source_look: 4 },
    GuestOutfit { id: "vicki-street-06", label: "牛仔短裤 + 露腰背心", category: "Vicki", source_key: VICKI, source_look: 5 },
    GuestOutfit { id: "vicki-sport-07", label: "卡其短裤 + 运动背心", category: "Vicki", source_key: VICKI, source_look: 6 },
    GuestOutfit { id: "vicki-street-08", label: "做旧牛仔短裤 + 背心", category: "Vicki", source_key: VICKI, source_look: 7 },
    GuestOutfit { id: "vicki-beach-09", label: "比基尼 + 热裤", category: "Vicki", source_key: VICKI, source_look: 8 },
    GuestOutfit { id: "vicki-street-10", label: "卡其短裤 + 休闲背心", category: "Vicki", source_key: VICKI, source_look: 9 },
    GuestOutfit { id: "vicki-street-11", label: "深色牛仔短裤 + 背心", category: "Vicki", source_key: VICKI, source_look: 10 },
    GuestOutfit { id: "vicki-beach-12", label: "比基尼 + 丁字裤", category: "Vicki", source_key: VICKI, source_look: 11 },
    GuestOutfit { id: "vicki-swim-13", label: "泳装 + 紧身衣套装", category: "Vicki", source_key: VICKI, source_look: 12 },
    GuestOutfit { id: "vicki-swim-14", label: "黑色紧身泳装", category: "Vicki", source_key: VICKI, source_look: 13 },
    GuestOutfit { id: "vicki-swim-15", label: "连体紧身内搭", category: "Vicki", source_key: VICKI, source_look: 14 },

    GuestOutfit { id: "mona-trend-01", label: "牛仔短裤 + 短款T恤", category: "Mona Lisa", source_key: MONALISA, source_look: 1 },
    GuestOutfit { id: "mona-night-02", label: "鸡尾酒连衣裙", category: "Mona Lisa", source_key: MONALISA, source_look: 4 },
    GuestOutfit { id: "mona-beach-03", label: "比基尼 + 丁字裤 + 裤袜", category: "Mona Lisa", source_key: MONALISA, source_look: 10 },
    GuestOutfit { id: "mona-club-04", label: "绑带内衣 + 黑丝套装", category: "Mona Lisa", source_key: MONALISA, source_look: 3 },
    GuestOutfit { id: "mona-club-05", label: "绑带内衣 + 丁字裤 + 裤袜", category: "Mona Lisa", source_key: MONALISA, source_look: 7 },
    GuestOutfit { id: "mona-club-06", label: "黑色绑带内衣 + 裤袜", category: "Mona Lisa", source_key: MONALISA, source_look: 8 },
    GuestOutfit { id: "mona-club-07", label: "绑带内衣 + 黑丝", category: "Mona Lisa", source_key: MONALISA, source_look: 9 },
    GuestOutfit { id: "mona-club-08", label: "泳装 + 黑色裤袜", category: "Mona Lisa", source_key: MONALISA, source_look: 5 },
    GuestOutfit { id: "mona-beach-09", label: "比基尼 + 丁字裤", category: "Mona Lisa", source_key: MONALISA, source_look: 11 },
    GuestOutfit { id: "mona-club-10", label: "黑色绑带内衣套装", category: "Mona Lisa", source_key: MONALISA, source_look: 0 },

    GuestOutfit { id: "roxy-street-01", label: "牛仔裤 + 毛领夹克", category: "Roxy", source_key: ROXY, source_look: 0 },
    GuestOutfit { id: "roxy-trend-02", label: "紧身裤 + 短款背心", category: "Roxy", source_key: ROXY, source_look: 4 },
    GuestOutfit { id: "roxy-sport-03", label: "热裤 + 卫衣 + 比基尼", category: "Roxy", source_key: ROXY, source_look: 7 },
    GuestOutfit { id: "roxy-sport-04", label: "运动裤 + 拉链卫衣", category: "Roxy", source_key: ROXY, source_look: 8 },
    GuestOutfit { id: "roxy-trend-05", label: "紧身裤 + 牛仔夹克", category: "Roxy", source_key: ROXY, source_look: 16 },
    GuestOutfit { id: "roxy-club-06", label: "紧身裙 + 露脐T恤", category: "Roxy", source_key: ROXY, source_look: 17 },
    GuestOutfit { id: "roxy-street-07", label: "牛仔夹克 + 紧身裙 + 挂脖上衣", category: "Roxy", source_key: ROXY, source_look: 19 },
    GuestOutfit { id: "roxy-street-08", label: "牛仔裤 + 短款背心", category: "Roxy", source_key: ROXY, source_look: 12 },

    GuestOutfit { id: "bae-street-01", label: "牛仔裤 + 卫衣套装", category: "Bae-Luxe", source_key: BAELUX, source_look: 0 },
    GuestOutfit { id: "bae-street-02", label: "牛仔裤 + 露腰背心 + 拉链卫衣", category: "Bae-Luxe", source_key: BAELUX, source_look: 2 },
    GuestOutfit { id: "bae-club-03", label: "紧身裙 + 黑色裤袜", category: "Bae-Luxe", source_key: BAELUX, source_look: 7 },
    GuestOutfit { id: "bae-night-04", label: "迷你连衣裙 + 裤袜", category: "Bae-Luxe", source_key: BAELUX, source_look: 10 },
    GuestOutfit { id: "bae-trend-05", label: "紧身裤 + 短款背心", category: "Bae-Luxe", source_key: BAELUX, source_look: 12 },
    GuestOutfit { id: "bae-street-06", label: "工装裤 + 圆领T恤", category: "Bae-Luxe", source_key: BAELUX, source_look: 16 },
    GuestOutfit { id: "bae-night-07", label: "毛领迷你裙套装", category: "Bae-Luxe", source_key: BAELUX, source_look: 18 },

    GuestOutfit { id: "delights-dress-01", label: "舞台迷你连衣裙", category: "Delights 舞者", source_key: DELIGHTS, source_look: 41 },
    GuestOutfit { id: "delights-dark-02", label: "黑色绑带舞台装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 3 },
    GuestOutfit { id: "delights-dark-03", label: "黑色紧身舞者装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 5 },
    GuestOutfit { id: "joh-stage-01", label: "黑色舞台热裤套装", category: "Joh 舞者", source_key: JOH, source_look: 0 },
    GuestOutfit { id: "joh-dress-02", label: "黑色迷你连衣裙", category: "Joh 舞者", source_key: JOH, source_look: 19 },
    GuestOutfit { id: "joh-dress-03", label: "深色泳装迷你裙", category: "Joh 舞者", source_key: JOH, source_look: 23 },
    GuestOutfit { id: "joh-stage-04", label: "黑色亮面舞者装", category: "Joh 舞者", source_key: JOH, source_look: 6 },
    GuestOutfit { id: "nine-dark-01", label: "黑色绑带舞台装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 28 },
    GuestOutfit { id: "nine-dark-02", label: "黑色亮面舞者装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 33 },
    GuestOutfit { id: "nine-swim-03", label: "深色泳装迷你裙", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 46 },

    GuestOutfit { id: "roxy-trend-09", label: "热裤 + 短款休闲上衣", category: "Roxy", source_key: ROXY, source_look: 1 },
    GuestOutfit { id: "roxy-club-10", label: "修身短裤 + 露腰上衣", category: "Roxy", source_key: ROXY, source_look: 2 },
    GuestOutfit { id: "roxy-street-11", label: "热裤 + 短款夹克", category: "Roxy", source_key: ROXY, source_look: 3 },
    GuestOutfit { id: "roxy-night-12", label: "迷你裙 + 修身背心", category: "Roxy", source_key: ROXY, source_look: 5 },
    GuestOutfit { id: "roxy-luxe-13", label: "黑色紧身裙 + 高跟鞋", category: "Roxy", source_key: ROXY, source_look: 9 },
    GuestOutfit { id: "roxy-beach-14", label: "清凉泳装外搭造型", category: "Roxy", source_key: ROXY, source_look: 10 },

    GuestOutfit { id: "bae-trend-08", label: "修身牛仔裤 + 露腰上衣", category: "Bae-Luxe", source_key: BAELUX, source_look: 1 },
    GuestOutfit { id: "bae-club-09", label: "紧身短裙 + 短款外套", category: "Bae-Luxe", source_key: BAELUX, source_look: 3 },
    GuestOutfit { id: "bae-night-10", label: "黑色迷你裙 + 高跟鞋", category: "Bae-Luxe", source_key: BAELUX, source_look: 4 },
    GuestOutfit { id: "bae-beach-11", label: "泳装 + 高腰泳裤", category: "Bae-Luxe", source_key: BAELUX, source_look: 8 },
    GuestOutfit { id: "bae-gala-12", label: "修身晚装 + 长手套", category: "Bae-Luxe", source_key: BAELUX, source_look: 13 },
    GuestOutfit { id: "bae-luxe-13", label: "高级紧身长裙 + 短外套", category: "Bae-Luxe", source_key: BAELUX, source_look: 14 },

    GuestOutfit { id: "delights-stage-04", label: "银色舞台比基尼套装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 0 },
    GuestOutfit { id: "delights-stage-05", label: "亮片舞台热裤套装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 1 },
    GuestOutfit { id: "delights-stage-06", label: "黑色舞台绑带装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 2 },
    GuestOutfit { id: "delights-stage-07", label: "性感舞台连衣裙", category: "Delights 舞者", source_key: DELIGHTS, source_look: 4 },
    GuestOutfit { id: "delights-stage-08", label: "霓虹舞台紧身装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 6 },
    GuestOutfit { id: "delights-stage-09", label: "亮面舞台两件套", category: "Delights 舞者", source_key: DELIGHTS, source_look: 8 },
    GuestOutfit { id: "delights-stage-10", label: "黑色舞台高叉装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 10 },
    GuestOutfit { id: "delights-stage-11", label: "金属色舞台泳装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 12 },
    GuestOutfit { id: "delights-stage-12", label: "华丽舞台晚装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 16 },
    GuestOutfit { id: "delights-stage-13", label: "清凉舞台迷你裙", category: "Delights 舞者", source_key: DELIGHTS, source_look: 20 },
    GuestOutfit { id: "delights-stage-14", label: "黑色蕾丝舞台装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 24 },
    GuestOutfit { id: "delights-stage-15", label: "亮片泳装舞台造型", category: "Delights 舞者", source_key: DELIGHTS, source_look: 28 },
    GuestOutfit { id: "delights-stage-16", label: "奢华舞台连体装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 32 },
    GuestOutfit { id: "delights-stage-17", label: "性感舞台短裙套装", category: "Delights 舞者", source_key: DELIGHTS, source_look: 36 },
    GuestOutfit { id: "delights-stage-18", label: "高级舞台泳装造型", category: "Delights 舞者", source_key: DELIGHTS, source_look: 40 },

    GuestOutfit { id: "joh-stage-05", label: "舞台热裤两件套", category: "Joh 舞者", source_key: JOH, source_look: 1 },
    GuestOutfit { id: "joh-stage-06", label: "银色亮面舞台装", category: "Joh 舞者", source_key: JOH, source_look: 2 },
    GuestOutfit { id: "joh-stage-07", label: "黑色高叉舞台装", category: "Joh 舞者", source_key: JOH, source_look: 3 },
    GuestOutfit { id: "joh-stage-08", label: "性感舞台比基尼", category: "Joh 舞者", source_key: JOH, source_look: 4 },
    GuestOutfit { id: "joh-stage-09", label: "清凉舞台迷你裙", category: "Joh 舞者", source_key: JOH, source_look: 5 },
    GuestOutfit { id: "joh-stage-10", label: "黑色蕾丝舞台装", category: "Joh 舞者", source_key: JOH, source_look: 7 },
    GuestOutfit { id: "joh-stage-11", label: "亮片舞台热裤套装", category: "Joh 舞者", source_key: JOH, source_look: 8 },
    GuestOutfit { id: "joh-stage-12", label: "高级舞台晚装", category: "Joh 舞者", source_key: JOH, source_look: 10 },
    GuestOutfit { id: "joh-stage-13", label: "黑色舞者紧身装", category: "Joh 舞者", source_key: JOH, source_look: 12 },
    GuestOutfit { id: "joh-stage-14", label: "金属色舞台迷你裙", category: "Joh 舞者", source_key: JOH, source_look: 14 },
    GuestOutfit { id: "joh-stage-15", label: "舞台泳装外搭造型", category: "Joh 舞者", source_key: JOH, source_look: 16 },
    GuestOutfit { id: "joh-stage-16", label: "奢华舞台两件套", category: "Joh 舞者", source_key: JOH, source_look: 20 },

    GuestOutfit { id: "nine-stage-04", label: "舞台泳装两件套", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 0 },
    GuestOutfit { id: "nine-stage-05", label: "黑色亮面舞台装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 4 },
    GuestOutfit { id: "nine-stage-06", label: "银色舞台紧身装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 8 },
    GuestOutfit { id: "nine-stage-07", label: "性感舞台热裤套装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 12 },
    GuestOutfit { id: "nine-stage-08", label: "黑色舞台高叉装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 16 },
    GuestOutfit { id: "nine-stage-09", label: "清凉舞台迷你裙", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 20 },
    GuestOutfit { id: "nine-stage-10", label: "高级舞台晚装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 24 },
    GuestOutfit { id: "nine-stage-11", label: "亮片舞台泳装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 32 },
    GuestOutfit { id: "nine-stage-12", label: "黑色蕾丝舞台装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 36 },
    GuestOutfit { id: "nine-stage-13", label: "奢华舞台紧身装", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 40 },
    GuestOutfit { id: "nine-stage-14", label: "性感舞台两件套", category: "NINE1NINE 舞者", source_key: NINE1NINE, source_look: 44 },

    GuestOutfit { id: "san-street-101", label: "短款T恤 + 修身牛仔短裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 2 },
    GuestOutfit { id: "san-trend-102", label: "短背心 + 直筒牛仔裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 4 },
    GuestOutfit { id: "san-sport-103", label: "运动内衣 + 工装裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 8 },
    GuestOutfit { id: "san-beach-104", label: "无肩带泳衣 + 牛仔裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 14 },
    GuestOutfit { id: "san-sport-105", label: "运动短裤 + 连帽卫衣", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 18 },
    GuestOutfit { id: "san-trend-106", label: "露腰T恤 + 做旧牛仔短裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 25 },
    GuestOutfit { id: "san-sport-107", label: "短款T恤 + 运动压缩裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 29 },
    GuestOutfit { id: "san-casual-108", label: "宽松连帽卫衣 + 牛仔裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 31 },
    GuestOutfit { id: "san-beach-109", label: "无肩带泳装 + 运动短裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 32 },
    GuestOutfit { id: "san-sport-110", label: "运动内衣 + 运动短裤", category: "San4San 街头女性", source_key: SAN4SAN, source_look: 36 },

    GuestOutfit { id: "kolt-casual-111", label: "休闲衬衫 + 背心 + 牛仔短裤", category: "Kolt 女性", source_key: KOLT, source_look: 0 },
    GuestOutfit { id: "kolt-sport-112", label: "拉链卫衣 + 运动内衣 + 牛仔短裤", category: "Kolt 女性", source_key: KOLT, source_look: 2 },
    GuestOutfit { id: "kolt-casual-113", label: "背心 + 牛仔短裤 + 打底裤", category: "Kolt 女性", source_key: KOLT, source_look: 4 },
    GuestOutfit { id: "kolt-beach-114", label: "无肩带泳衣 + 牛仔裤", category: "Kolt 女性", source_key: KOLT, source_look: 6 },
    GuestOutfit { id: "kolt-beach-115", label: "无肩带泳装 + 牛仔短裤", category: "Kolt 女性", source_key: KOLT, source_look: 9 },
    GuestOutfit { id: "kolt-casual-116", label: "休闲衬衫 + 运动内衣 + 牛仔短裤", category: "Kolt 女性", source_key: KOLT, source_look: 10 },
    GuestOutfit { id: "kolt-street-117", label: "叠穿连帽衫 + 修身牛仔短裤", category: "Kolt 女性", source_key: KOLT, source_look: 12 },
    GuestOutfit { id: "kolt-beach-118", label: "无肩带泳装 + 打底裤", category: "Kolt 女性", source_key: KOLT, source_look: 17 },
    GuestOutfit { id: "kolt-street-119", label: "短背心 + 连帽夹克 + 牛仔裤", category: "Kolt 女性", source_key: KOLT, source_look: 19 },
    GuestOutfit { id: "kolt-sport-120", label: "运动内衣 + 休闲衬衫 + 运动裤", category: "Kolt 女性", source_key: KOLT, source_look: 34 },

    GuestOutfit { id: "king-street-121", label: "圆领短袖 + 牛仔短裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 3 },
    GuestOutfit { id: "king-casual-122", label: "休闲衬衫 + 比基尼 + 牛仔裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 6 },
    GuestOutfit { id: "king-casual-123", label: "休闲背心 + 运动短裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 7 },
    GuestOutfit { id: "king-casual-124", label: "叠穿衬衫 + 背心 + 牛仔短裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 9 },
    GuestOutfit { id: "king-sport-125", label: "拉链卫衣 + 背心 + 运动短裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 11 },
    GuestOutfit { id: "king-beach-126", label: "比基尼 + 牛仔短裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 14 },
    GuestOutfit { id: "king-casual-127", label: "叠穿衬衫 + 背心 + 运动短裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 20 },
    GuestOutfit { id: "king-street-128", label: "叠穿衬衫 + 运动短裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 24 },
    GuestOutfit { id: "king-beach-129", label: "比基尼 + 牛仔裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 29 },
    GuestOutfit { id: "king-casual-130", label: "叠穿衬衫 + 背心 + 打底裤", category: "Kingfishers 女性", source_key: KINGFISHERS_CROWD, source_look: 36 },

    GuestOutfit { id: "guardia-sport-131", label: "短款衬衫 + 打底裤", category: "Guardia 女性", source_key: GUARDIA, source_look: 3 },
    GuestOutfit { id: "guardia-luxe-132", label: "束腰连衣裙 + 丁字裤", category: "Guardia 女性", source_key: GUARDIA, source_look: 5 },
    GuestOutfit { id: "guardia-trend-133", label: "牛仔夹克 + 运动内衣 + 打底裤", category: "Guardia 女性", source_key: GUARDIA, source_look: 6 },
    GuestOutfit { id: "guardia-street-134", label: "工装裤 + 短款T恤", category: "Guardia 女性", source_key: GUARDIA, source_look: 8 },
    GuestOutfit { id: "guardia-luxe-135", label: "连体内衣 + 牛仔短裤", category: "Guardia 女性", source_key: GUARDIA, source_look: 11 },
    GuestOutfit { id: "guardia-luxe-136", label: "迷你连衣裙 + 丁字裤", category: "Guardia 女性", source_key: GUARDIA, source_look: 12 },
    GuestOutfit { id: "guardia-luxe-137", label: "铅笔裙 + 短背心 + 丁字裤", category: "Guardia 女性", source_key: GUARDIA, source_look: 13 },
    GuestOutfit { id: "guardia-luxe-138", label: "牛仔夹克 + 迷你连衣裙", category: "Guardia 女性", source_key: GUARDIA, source_look: 16 },
    GuestOutfit { id: "guardia-luxe-139", label: "连体内衣 + 铅笔裙", category: "Guardia 女性", source_key: GUARDIA, source_look: 22 },
    GuestOutfit { id: "guardia-luxe-140", label: "薄荷绿短裙 + 猫眼墨镜 + 丸子头", category: "Guardia 女性", source_key: GUARDIA, source_look: 38 },

    GuestOutfit { id: "final-street-141", label: "牛仔夹克 + 短袖 + 牛仔裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 3 },
    GuestOutfit { id: "final-beach-142", label: "比基尼 + 牛仔裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 5 },
    GuestOutfit { id: "final-biker-143", label: "机车夹克 + 比基尼 + 牛仔裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 9 },
    GuestOutfit { id: "final-trend-144", label: "牛仔夹克 + 短背心 + 牛仔短裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 13 },
    GuestOutfit { id: "final-street-145", label: "牛仔夹克 + 短袖 + 牛仔裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 16 },
    GuestOutfit { id: "final-biker-146", label: "牛仔夹克 + 短背心 + 机车裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 18 },
    GuestOutfit { id: "final-beach-147", label: "比基尼 + 牛仔短裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 20 },
    GuestOutfit { id: "final-street-148", label: "短背心 + 牛仔短裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 25 },
    GuestOutfit { id: "final-biker-149", label: "机车裤 + 比基尼", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 29 },
    GuestOutfit { id: "final-biker-150", label: "机车夹克 + 比基尼 + 牛仔裤", category: "Final Chapter 女性", source_key: FINALCHAPTER, source_look: 30 },

            $($special)*
        ];
    };
}

include!("special_roster.inc");

pub fn guest(index: usize) -> Option<&'static GuestOutfit> {
    GUEST_OUTFITS.get(index)
}

#[cfg(test)]
mod tests {
    use super::{guest, ALL, CS_BAILEY_MOORE, GUEST_OUTFITS};

    #[test]
    fn complete_protagonists_use_complete_model_keys() {
        assert_eq!(ALL[0].0, "mandy");
        assert_eq!(ALL[1].0, "vicki");
        assert_eq!(ALL[1].2, 0x6307_3d1e_e4a0_783a);
        assert_eq!(ALL.len(), 3);
        assert_eq!(ALL[2], ("bailey", "Bailey Moore", CS_BAILEY_MOORE, b'f'));
    }

    #[test]
    fn every_protagonist_card_has_a_distinct_complete_model_key() {
        let mut keys = std::collections::HashSet::new();
        for character in &ALL[2..] {
            assert!(
                keys.insert(character.2),
                "{} reuses another protagonist model key {:#018x}",
                character.0,
                character.2
            );
            assert!(
                !super::uses_catalog_identity(character.0),
                "{} is a component pack and cannot be advertised as a complete ped",
                character.0
            );
        }
    }

    #[test]
    fn removing_guest_cards_preserves_clothing_catalogue() {
        let look = guest(139).expect("Guardia's selected catalogue look");
        assert_eq!(look.category, "Guardia 女性");
        assert_eq!(look.source_look, 38);
        assert_eq!(look.label, "薄荷绿短裙 + 猫眼墨镜 + 丸子头");
    }

    #[test]
    fn guest_catalogue_has_three_hundred_unique_looks() {
        assert_eq!(GUEST_OUTFITS.len(), 300);
        let mut seen = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        for outfit in GUEST_OUTFITS {
            assert!(!outfit.label.is_empty());
            assert!(!outfit.category.is_empty());
            assert!(ids.insert(outfit.id));
            assert!(seen.insert((outfit.source_key, outfit.source_look)));
        }
        assert_eq!(guest(149).map(|o| o.id), Some("final-biker-150"));
        assert_eq!(guest(150).map(|o| o.id), Some("special-151"));
        assert_eq!(guest(299).map(|o| o.id), Some("special-300"));
        assert!(guest(300).is_none());
    }

    #[test]
    fn guest_catalogue_has_no_male_rig_or_dress_pants_presets() {
        // Previously decoded as male-rig outfits despite their clothing labels. They are
        // replaced by verified fr1 female looks; keep them out if the catalogue is edited.
        const REMOVED_MALE_LATIN_LOOKS: [usize; 28] = [
            13, 15, 17, 19, 21, 40, 41, 42, 47, 48, 49, 97, 98, 109, 111, 119, 120, 127, 131, 143,
            165, 172, 173, 175, 176, 238, 239, 262,
        ];
        for outfit in GUEST_OUTFITS {
            assert_ne!(outfit.source_key, 0xd866_6d2f_994a_7056);
            assert!(
                !outfit.label.contains("礼服西裤"),
                "{} still advertises formal dress pants",
                outfit.id
            );
            if outfit.source_key == super::HC_SEXY_YOUNG_LATINOS {
                assert!(
                    !REMOVED_MALE_LATIN_LOOKS.contains(&outfit.source_look),
                    "{} reintroduced male-rig look {}",
                    outfit.id,
                    outfit.source_look
                );
            }
        }
        assert_eq!(guest(154).map(|o| o.category), Some("Final Chapter 女性"));
        assert_eq!(
            guest(263).map(|o| o.label),
            Some("机车夹克 + 宽松背心 + 牛仔裤")
        );
    }

    #[test]
    fn every_guest_look_index_is_inside_its_parsed_catalogue() {
        for outfit in GUEST_OUTFITS {
            assert!(
                crate::catalog::pieces(outfit.source_key, outfit.source_look).is_some(),
                "{} has no decoded stable pieces",
                outfit.id
            );
        }
    }

    #[test]
    fn every_guest_source_has_a_streaming_collection_hash() {
        for outfit in GUEST_OUTFITS {
            assert_ne!(
                super::source_collection(outfit.source_key),
                0,
                "{} ({}) has no outfit collection request hash",
                outfit.id,
                outfit.category
            );
        }
        assert_eq!(super::source_collection(0x33cd_4d3d_cc66_79eb), 0xDEE0_22ED);
        assert_eq!(super::source_collection(0x9a52_f709_478a_4594), 0x0C1F_8707);
    }
}
