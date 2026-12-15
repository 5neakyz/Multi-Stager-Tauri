//! Simulator tests. They run at the unit-test time scale (× 0.02), so a
//! realistic 18 s install takes ~0.4 s here.

use super::*;
use crate::parsing::fields;

fn drain(sim: &mut SimTransport, wait: Duration) -> String {
    let mut out = Vec::new();
    let deadline = Instant::now() + wait;
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        let n = sim.read(&mut buf, Duration::from_millis(10)).unwrap();
        out.extend_from_slice(&buf[..n]);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A configured device on its own id (tests share the global device list,
/// so every test uses ids no other test uses).
fn sim_with(id: u32, model: SimModel, behaviour: SimBehaviour) -> SimTransport {
    let imei = format!("35123456{id:06}");
    add_for_test(SimDevice {
        id,
        model,
        behaviour,
        imei: format!("{imei}{}", luhn_check_digit(&imei)),
        dvr: SimDvr::Fitted,
    });
    let name = format!("SIM{id}");
    let mut sim = SimTransport::new(&name, id);
    sim.ack_delay = Duration::ZERO;
    sim
}

/// Put the unit in download mode with `payload` received, then finish it.
fn download(sim: &mut SimTransport, payload: &[u8]) {
    sim.enter_download_for_test();
    if let Mode::Download(dl) = &mut sim.mode {
        dl.data = payload.to_vec();
    }
    sim.finish_download();
}

fn firmware_image(version: &str) -> Vec<u8> {
    let mut image = vec![0u8; 20_000];
    image.extend_from_slice(format!("V{version},FrSz").as_bytes());
    image
}

#[test]
fn draws_main_menu_on_escape() {
    let mut sim = SimTransport::new_for_test("SIMT1");
    sim.write_all(&[ESC]).unwrap();
    assert!(drain(&mut sim, Duration::from_millis(30)).contains("Main Menu"));
}

#[test]
fn unresponsive_unit_stays_silent() {
    let mut sim = SimTransport::new("SIMT4", 4);
    sim.write_all(&[ESC]).unwrap();
    assert!(drain(&mut sim, Duration::from_millis(30)).is_empty());
}

#[test]
fn luhn_and_random_imei() {
    // Well-known example IMEI 49015420323751-8.
    assert_eq!(luhn_check_digit("49015420323751"), 8);
    for _ in 0..50 {
        let imei = random_imei();
        assert!(valid_imei(&imei), "{imei}");
        assert!(imei.starts_with("35"));
        assert_eq!(luhn_check_digit(&imei[..14]), imei.as_bytes()[14] - b'0');
    }
    assert_ne!(random_imei(), random_imei());
}

#[test]
fn configured_device_sets_type_behaviour_and_imei() {
    let mut sim = sim_with(77, SimModel::Ml30, SimBehaviour::Normal);
    assert_eq!(sim.model.family(), "MTU4");
    assert_eq!(sim.kind, SimBehaviour::Normal);
    let imei = sim.imei.clone();
    sim.write_all(&[ESC, b'4']).unwrap();
    let out = drain(&mut sim, Duration::from_millis(60));
    assert!(out.contains(&imei), "{out}");
    assert!(out.contains(&format!("MTU4-{}", &imei[9..])), "{out}");
    // Unconfigured ids keep the original layout.
    assert_eq!(
        SimTransport::new("SIM4", 4).kind,
        SimBehaviour::Unresponsive
    );
}

#[test]
fn pulled_unit_is_silent_and_inserted_unit_boots_with_new_imei() {
    let mut sim = SimTransport::new_for_test("SIMT5");
    let old_imei = sim.imei.clone();
    assert!(unit_present("SIMT5"));
    pull_unit("SIMT5").unwrap();
    assert!(!unit_present("SIMT5"));
    sim.write_all(&[ESC]).unwrap(); // not seen yet: the pull lands on the next read
    let _ = drain(&mut sim, Duration::from_millis(30));
    sim.write_all(&[ESC]).unwrap();
    assert!(drain(&mut sim, Duration::from_millis(30)).is_empty());

    insert_unit("SIMT5").unwrap();
    let boot = drain(&mut sim, Duration::from_millis(150));
    // Power-on: RTC not set yet.
    assert!(boot.contains("01/01/70,00:00:00 Hello from SG14"), "{boot}");
    assert_ne!(sim.imei, old_imei);
    // Deaf for the first seconds after power-on.
    sim.write_all(&[ESC]).unwrap();
    assert!(!drain(&mut sim, Duration::from_millis(30)).contains("Main Menu"));
    sim.deaf_until = None;
    sim.write_all(&[ESC, b'4']).unwrap();
    let status = drain(&mut sim, Duration::from_millis(60));
    assert!(status.contains(&sim.imei.clone()), "{status}");
    // Not connected: refused.
    assert!(pull_unit("SIMT-none").is_err());
    drop(sim);
    assert!(insert_unit("SIMT5").is_err());
}

#[test]
fn no_server_and_no_gps_units_never_get_there() {
    // Long after boot: everyone else would be connected with a fix.
    let no_server = sim_with(78, SimModel::Sg14, SimBehaviour::NoServer);
    let link = no_server.link();
    assert_eq!(
        (link.gprs, link.server, link.gps_fix),
        (Gprs::Connected, false, true)
    );
    let no_gps = sim_with(79, SimModel::Sg14, SimBehaviour::NoGps);
    let link = no_gps.link();
    assert_eq!(
        (link.gprs, link.server, link.gps_fix, link.sats),
        (Gprs::Connected, true, false, 0)
    );
}

#[test]
fn finds_version_in_image() {
    assert_eq!(
        find_version(b"\x00\x01SG14 V 24.5.2.1\x00"),
        Some("24.5.2.1".into())
    );
    assert_eq!(find_version(b"no version 1.2 here"), None);
    // Letter suffix, also followed by `.I1`.
    assert_eq!(
        find_version(b"V26.9.3.3F,FrSz:724992"),
        Some("26.9.3.3F".into())
    );
    assert_eq!(
        find_version(b"SG301S_V_26.9.3.3F.I1_DD41"),
        Some("26.9.3.3F".into())
    );
    // Not a suffix: part of a word.
    assert_eq!(find_version(b"1.2.3AB"), Some("1.2.3".into()));
}

/// Every family's status screen goes through the app's own parser.
#[test]
fn status_screens_parse_for_every_family() {
    for (id, model, fam) in [
        (80, SimModel::Sg14, "SG14"),
        (81, SimModel::Ml12, "ML12"),
        (82, SimModel::Sg301, "SG301S"),
        (83, SimModel::Ml30, "MTU4"),
    ] {
        let mut sim = sim_with(id, model, SimBehaviour::Normal);
        let imei = sim.imei.clone();
        sim.draw_status();
        let screen = drain(&mut sim, Duration::from_millis(20)).replace('\r', "\n");
        let f = fields::parse(&screen);
        assert_eq!(f.imei.as_deref(), Some(imei.as_str()), "{fam}: {screen}");
        assert_eq!(f.family.as_deref(), Some(fam), "{fam}: {screen}");
        assert_eq!(f.gprs.as_deref(), Some("Connected"), "{fam}");
        assert_eq!(f.server_connection.as_deref(), Some("Connected"), "{fam}");
        assert_eq!(f.gps.as_deref(), Some("TRUE"), "{fam}");
        let bt = f.bt_name.unwrap_or_default();
        assert!(bt.ends_with(&imei[9..]), "{fam}: BT name {bt:?}");
        let (factory, _, _) = model.factory_firmware();
        // The app ignores a letter suffix (26.9.3.2F → 26.9.3.2).
        assert!(
            factory.starts_with(f.fw_version.as_deref().unwrap_or("-")),
            "{fam}"
        );
    }
}

/// Just after boot: blank IP / IMSI / ICCID / BT name, as on the ML12 log.
#[test]
fn fields_are_blank_until_known() {
    let mut sim = sim_with(84, SimModel::Ml12, SimBehaviour::Normal);
    sim.boot = Instant::now();
    sim.draw_status();
    let screen = drain(&mut sim, Duration::from_millis(20)).replace('\r', "\n");
    let f = fields::parse(&screen);
    assert_eq!(f.gprs.as_deref(), Some("Trying"));
    assert_eq!(f.server_connection.as_deref(), Some("Not Connected"));
    assert_eq!(f.gps.as_deref(), Some("FALSE"));
    assert_eq!(f.iccid, None, "{screen}");
    assert_eq!(f.bt_name, None, "{screen}");
    assert!(screen.contains("Uptime: 00.00:00:00"), "{screen}");
}

#[test]
fn sg14_firmware_install_is_silent_then_boots_deaf() {
    let mut sim = sim_with(85, SimModel::Sg14, SimBehaviour::Normal);
    download(&mut sim, &firmware_image("26.12.0.5"));
    let out = drain(&mut sim, Duration::from_millis(100));
    assert!(out.contains("PI: New firmware ver 26.12.0.5"), "{out}");
    assert!(out.contains("Resetting in two seconds..."), "{out}");
    // Bootloader copying the image: silent and deaf (realistic 20 s → 0.4 s).
    sim.write_all(&[ESC]).unwrap();
    assert!(!out.contains("Hello"));
    let boot = drain(&mut sim, Duration::from_millis(400));
    assert!(boot.contains("Hello from SG14"), "{boot}");
    assert!(!boot.contains("Main Menu"), "ESC during install was ignored");
    assert!(boot.contains("Starting Main Loop"), "{boot}");
    sim.write_all(&[ESC, b'4']).unwrap();
    let status = drain(&mut sim, Duration::from_millis(30));
    assert!(status.contains("Ver\t\t:26.12.0.5"), "{status}");
}

#[test]
fn ml12_firmware_install_boots_twice() {
    let mut sim = sim_with(86, SimModel::Ml12, SimBehaviour::Normal);
    download(&mut sim, &firmware_image("26.12.0"));
    // First boot after 2 s finds the image and goes deaf replacing it.
    let first = drain(&mut sim, Duration::from_millis(120));
    assert!(first.contains("Hello from ML12"), "{first}");
    assert!(first.contains("PI: Replacing.."), "{first}");
    assert!(!first.contains("Starting Main Loop"), "{first}");
    sim.write_all(&[ESC]).unwrap();
    // ~28 s later (0.56 s here): POR, OptionReg, second boot.
    let second = drain(&mut sim, Duration::from_millis(800));
    assert!(!second.contains("Main Menu"), "ESC while replacing was ignored");
    assert!(second.contains("OptionReg current"), "{second}");
    assert!(second.contains("Starting Main Loop"), "{second}");
}

#[test]
fn personality_and_certificate_pushes() {
    let mut sim = sim_with(87, SimModel::Sg301, SimBehaviour::Normal);
    download(
        &mut sim,
        b"CONFIG\r\n\r\nHostIP   10.59.114.11\r\nPersonalityVer P1\r\n",
    );
    let out = drain(&mut sim, Duration::from_millis(120));
    assert!(out.contains("Starting reboot sequence..."), "{out}");
    assert!(!out.contains("PI:"), "no PI line for a personality: {out}");
    assert!(out.contains("Debug on PORTA!!!"), "SG301 boot: {out}");
    assert_eq!(sim.flash.host_ip, "10.59.114.11");

    sim.deaf_until = None;
    let cert: Vec<u8> = (0..1066u32).map(|i| (i * 7 % 251) as u8).collect();
    download(&mut sim, &cert);
    let out = drain(&mut sim, Duration::from_millis(120));
    assert!(out.contains("PIRC: New root certificate"), "{out}");
    let key = sim.flash.root_key.clone().expect("root key installed");
    assert_eq!(key.len(), 40);
    sim.deaf_until = None;
    sim.write_all(&[ESC, b'4']).unwrap();
    let status = drain(&mut sim, Duration::from_millis(30));
    assert!(status.contains(&format!("Root Key Hash\t:{key}")), "{status}");
}

#[test]
fn erase_config_prompts_and_redraws_the_menu() {
    let mut sim = sim_with(88, SimModel::Sg14, SimBehaviour::Normal);
    sim.write_all(&[ESC, b'9', b'h', b'y']).unwrap();
    let out = drain(&mut sim, Duration::from_millis(60));
    assert!(out.contains("Erase Config? Y/N?"), "{out}");
    assert!(out.contains("Erase Config done..."), "{out}");
    let after = out.rsplit("Erase Config done...").next().unwrap_or_default();
    assert!(after.contains("Main Menu"), "menu redrawn by the unit: {out}");
    assert_eq!(sim.flash.host_ip, "0.0.0.0");
}

#[test]
fn ml12_main_menu_has_no_system_info() {
    let mut sim = sim_with(89, SimModel::Ml12, SimBehaviour::Normal);
    sim.write_all(&[ESC]).unwrap();
    let menu = drain(&mut sim, Duration::from_millis(20));
    assert!(!menu.contains("g - System Info"), "{menu}");
    assert!(!menu.contains("2 - Logs"), "{menu}");
    sim.write_all(b"g").unwrap();
    assert!(drain(&mut sim, Duration::from_millis(20)).is_empty());
}

#[test]
fn debug_chatter_stops_when_the_menu_opens() {
    let mut sim = sim_with(90, SimModel::Sg14, SimBehaviour::Normal);
    sim.boot_now(BootKind::Normal);
    sim.deaf_until = None; // skip to "main loop running"
    sim.write_all(&[ESC]).unwrap();
    let out = drain(&mut sim, Duration::from_millis(150));
    let after_menu = out.rsplit("Enter option >").next().unwrap_or_default();
    assert!(!after_menu.contains("Debug on PORTA"), "{out}");
}

#[test]
fn battery_unit_sleeps_wakes_and_drops_gprs() {
    let mut sim = sim_with(92, SimModel::Sg301, SimBehaviour::OnBattery);
    // Asleep when the port opens: the first ESC only starts the wake-up.
    sim.write_all(&[ESC]).unwrap();
    assert!(!drain(&mut sim, Duration::from_millis(30)).contains("Main Menu"));
    let wake = drain(&mut sim, Duration::from_millis(200));
    assert!(wake.contains("Debug on PORTA!!!"), "{wake}");
    assert!(wake.contains("Supply is 0.00, state Off"), "{wake}");
    sim.write_all(&[ESC, b'4']).unwrap();
    let status = drain(&mut sim, Duration::from_millis(30));
    assert!(status.contains("Power\t\t:Off (0.00v)"), "{status}");
    assert!(status.contains("Shut Down\t:60s"), "{status}");

    // No keys for 33 s (realistic): GPRS shuts down.
    sim.boot = Instant::now() - Duration::from_secs(5);
    sim.last_activity = Instant::now() - sim.t(BATTERY_GPRS_OFF_MS);
    let link = sim.link();
    assert_eq!((link.gprs, link.server), (Gprs::Disabled, false));
    // A minute without keys: asleep again, silent.
    sim.last_activity = Instant::now() - sim.t(BATTERY_SLEEP_MS);
    let _ = drain(&mut sim, Duration::from_millis(20));
    assert!(matches!(sim.mode, Mode::Asleep { .. }));
    sim.write_all(&[ESC]).unwrap();
    assert!(drain(&mut sim, Duration::from_millis(30)).is_empty());
}

// ---- DVR Commissioning screen ------------------------------------------------------------

fn sim_with_dvr(id: u32, dvr: SimDvr) -> SimTransport {
    let imei = format!("35123456{id:06}");
    add_for_test(SimDevice {
        id,
        model: SimModel::Sg14,
        behaviour: SimBehaviour::Normal,
        imei: format!("{imei}{}", luhn_check_digit(&imei)),
        dvr,
    });
    SimTransport::new(&format!("SIM{id}"), id)
}

/// What the app's screen buffer would hold after `out`.
fn screen_of(out: &str) -> String {
    let mut buf = crate::device::screen::ScreenBuffer::default();
    buf.feed(out.as_bytes());
    buf.text()
}

#[test]
fn dvr_screen_opens_with_lowercase_keys_and_redraws() {
    use crate::parsing::dvr;
    let mut sim = sim_with_dvr(160, SimDvr::Fitted);
    sim.write_all(&[ESC, b'9', b'e']).unwrap();
    assert!(drain(&mut sim, Duration::from_millis(30)).contains("o - DVR Commissioning"));
    sim.write_all(b"o").unwrap();
    let out = drain(&mut sim, Duration::from_millis(30));
    let snap = dvr::parse(&screen_of(&out)).expect("complete DVR frame");
    // Already up 5 min: the DVR is healthy.
    assert!(snap.connected());
    assert_eq!(snap.fault_code(), Some(0));
    assert_eq!((snap.detected_count(), snap.ok_count()), (4, 4));
    assert_eq!(snap.status.as_ref().unwrap().code, "A1");
    let first = snap.last_server_secs.unwrap();
    // Redraws every second; the counter goes up.
    let out = drain(&mut sim, Duration::from_millis(1_150));
    let again = dvr::parse(&screen_of(&out)).expect("redrawn");
    assert!(again.last_server_secs.unwrap() > first);
    // ESC leaves it.
    sim.write_all(&[ESC]).unwrap();
    let out = drain(&mut sim, Duration::from_millis(1_100));
    assert!(out.contains("Main Menu"));
    assert!(!out.contains("DVR Commissioning"), "no redraw after ESC");
}

#[test]
fn dvr_screen_ignores_upper_case_keys() {
    let mut sim = sim_with_dvr(161, SimDvr::Fitted);
    // (The Device Info menu after `e` names the screen, so look for its last line.)
    let opened = |out: String| out.contains(crate::parsing::dvr::END_MARKER);
    sim.write_all(&[ESC, b'9', b'E', b'O']).unwrap();
    assert!(!opened(drain(&mut sim, Duration::from_millis(30))));
    sim.write_all(&[ESC, b'9', b'e', b'O']).unwrap();
    assert!(!opened(drain(&mut sim, Duration::from_millis(30))));
    sim.write_all(&[ESC, b'9', b'e', b'o']).unwrap();
    assert!(opened(drain(&mut sim, Duration::from_millis(30))));
}

#[test]
fn dvr_frame_matches_the_captured_layout() {
    let state = profile::DvrSim {
        connected: true,
        cameras: [Some(("01", "02")); 4],
        fault: 200,
        cameras_on: true,
        last_server_secs: 88,
    };
    let frame = profile::dvr_screen(&state);
    let captured = include_str!("../../../tests/fixtures/dvr_standard.txt");
    let ours: Vec<&str> = frame.trim_start_matches("\x1b[2J").split("\r\n").collect();
    let theirs: Vec<&str> = captured.split('\n').collect();
    assert_eq!(ours, theirs);
}

#[test]
fn dvr_comes_up_after_a_boot() {
    use crate::parsing::dvr;
    let mut sim = sim_with_dvr(162, SimDvr::Fitted);
    sim.boot = Instant::now();
    assert!(!sim.dvr_state().connected);
    // × 0.02: Connected at 160 ms, last camera OK at 720 ms.
    std::thread::sleep(Duration::from_millis(200));
    let s = sim.dvr_state();
    assert!(s.connected);
    assert_eq!(s.fault, 20, "waiting for cameras");
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(sim.dvr_state().fault, 200, "cameras coming up");
    std::thread::sleep(Duration::from_millis(400));
    let s = sim.dvr_state();
    assert_eq!((s.fault, s.cameras_on), (0, true));
    let snap = dvr::parse(&screen_of(&profile::dvr_screen(&s))).unwrap();
    assert!(snap.all_detected_ok());
}

#[test]
fn dvr_options_fault_and_not_fitted() {
    use crate::parsing::dvr;
    let fault = sim_with_dvr(163, SimDvr::CameraFault).dvr_state();
    let snap = dvr::parse(&screen_of(&profile::dvr_screen(&fault))).unwrap();
    assert_eq!(snap.fault_code(), Some(200));
    assert_eq!(snap.cameras[1].status.as_deref(), Some("01"));
    assert!(!snap.cameras[1].ok());

    let none = sim_with_dvr(164, SimDvr::None).dvr_state();
    let snap = dvr::parse(&screen_of(&profile::dvr_screen(&none))).unwrap();
    assert!(!snap.connected());
    assert_eq!(snap.detected_count(), 0);
    assert_eq!(snap.mac, None);
}

#[test]
fn old_sim_device_settings_have_a_dvr() {
    let d: SimDevice =
        serde_json::from_str(r#"{"id":1,"model":"sg14","behaviour":"normal","imei":"350000000000001"}"#)
            .unwrap();
    assert_eq!(d.dvr, SimDvr::Fitted);
}
