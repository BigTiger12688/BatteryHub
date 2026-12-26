//! Upstream src/drivers at c46ba83205b33097d26b7e22fb43f7fad679c5ec.
//! This checks coverage documentation and links. It does not emulate hardware.
use std::{collections::BTreeSet, path::Path};

#[test]
fn upstream_driver_ledger_is_complete() {
    let expected="airpods airpods_aap ajazz_ak992 ajazz_aula_receivers akg akko akko_keyboard alienware arbiter areson armorx astro atk_bitmouse atk_keyboard atk_mercury atk_serial audeze aula aula_headset aula_mouse autodetect barracuda_pro beitong ble_adverts bloody cherry chimera coolermaster corsair crociris dareu darkrim darmoshark dexp eightbitdo endgame endgame_we endorfy event_decoders eweadn fantech fastpair finalmouse flydigi fnatic_eweadn_x23 fractal galaxy_buds gamebooster gamesir gamesir_ble gamesir_sapjoy gamesir_sapjoy_protocol generic glorious glorious_model_i2 graphite headset_chips headsetcontrol hecate_g5m_pro hecate_mojhon hid_battery_class huawei_freebuds hub_5565_headsets hyperx ichip_keyboard ikf jabra jbl jbl_speaker keychron known_receivers kysona lamzu logitech logitech_centurion logitech_events logitech_g435_0acb logitech_g435_0adf logitech_g435_jieli logitech_g735 machenike maono marshall mchose mchose_a5 mchose_g3 mchose_headset mchose_keyboard mchose_modern mchose_v9pro mchose_v9turbo misc_mice ml903_nearlink moondrop moto_buds msi niceboy ninjutso nothing_ear nuphy nuphy_halo96 nzxt phonelink piao plantronics playstation playstation_link pressplay_icarus pulsar pwnage raigor rapoo rawm razer razer_headset razer_kraken_v3pro redragon_evision roccat rog rongyuan royal_kludge scuf scyrox semico sinowealth_receiver solakaka sonix sony_headphones sony_inzone sony_pulse3d soundcore sprime steam_controller steelseries steelseries_elite switch_pro turtlebeach unsupported vaxee vgn vgn_client vgn_protocol via_dongle wlmouse wobkey xenta_protocol xiaomi xiberia xinput zebronics zenith zhuaudio zowie".split_whitespace().collect::<BTreeSet<_>>();
    let mut actual = BTreeSet::new();
    for ledger in [
        include_str!("../docs/driver-input.tsv"),
        include_str!("../docs/driver-audio.tsv"),
        include_str!("../docs/driver-bt.tsv"),
        include_str!("../docs/driver-helper.tsv"),
    ] {
        for line in ledger.lines() {
            let fields: Vec<_> = line.split('\t').collect();
            assert_eq!(fields.len(), 4, "{line}");
            assert!(actual.insert(fields[0]), "duplicate {line}");
            assert!(
                fields[1].starts_with("src/")
                    && fields[1].ends_with(".rs")
                    && Path::new(fields[1]).is_file(),
                "{line}"
            );
            assert!(fields[2] == "ported" && !fields[3].is_empty(), "{line}");
        }
    }
    assert_eq!(actual, expected);
}
