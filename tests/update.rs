//! Mise à jour : tout ce qui vient du réseau est refusé au moindre doute.
use rquicklook::config::{Config, Updates};
use rquicklook::update::{checksum, latest, may_attempt, Attempt, Version, RETRY};
use std::time::Duration;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn versions_are_ordered_numerically() {
    assert!(v("0.10.0") > v("0.9.9"));
    assert!(v("1.0.0") > v("0.99.99"));
    assert_eq!(v("0.6.0").to_string(), "0.6.0");
    for bad in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "1.2.3-beta",
        "+1.2.3",
        "1. 2.3",
        "v1.2.3",
        "1.2.99999999999",
    ] {
        assert!(Version::parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn only_our_release_address_is_understood() {
    let base = "https://github.com/WinstoneDev/RQuickLook/releases/tag/";
    assert_eq!(latest(&format!("{base}v0.6.0")), Some(v("0.6.0")));
    for bad in [
        format!("{base}0.6.0"),
        format!("{base}v0.6.0/../../x"),
        format!("{base}v0.6.0?x=1"),
        "https://github.com/WinstoneDev/RQuickLook/releases".into(),
        "https://example.com/WinstoneDev/RQuickLook/releases/tag/v9.0.0".into(),
        "http://github.com/WinstoneDev/RQuickLook/releases/tag/v9.0.0".into(),
    ] {
        assert_eq!(latest(&bad), None, "{bad}");
    }
}

#[test]
fn checksum_requires_the_exact_file_once() {
    let hash = "fb18219b1ba1fb5474924371f68f7a1fa2f79bd1712d37cb122a7a06f8fa4e5a";
    let line = |name: &str| format!("{hash}  {name}\n");
    let sums = line("a-setup-x86.exe") + &line("a-setup-x64.exe");
    let found = checksum(&sums, "a-setup-x64.exe").unwrap();
    assert_eq!((found[0], found[31]), (0xFB, 0x5A));
    assert_eq!(checksum(&sums, "setup-x64.exe"), None);
    assert_eq!(checksum(&sums.repeat(2), "a-setup-x64.exe"), None);
    assert_eq!(checksum("abcd  a.exe\n", "a.exe"), None);
    assert_eq!(
        checksum(&format!("{}  a.exe", "é".repeat(32)), "a.exe"),
        None
    );
    assert_eq!(
        checksum(&format!("{}  a.exe", "+1".repeat(32)), "a.exe"),
        None
    );
}

/// Sans cette règle, une installation qui échoue relancerait l'application en boucle.
#[test]
fn a_failed_version_waits_before_another_attempt() {
    let start = Duration::from_secs(1_000_000);
    let last = Attempt {
        version: v("0.6.0"),
        at: start,
    };
    assert_eq!(Attempt::parse(&last.to_string()), Some(last));
    assert_eq!(Attempt::parse("n'importe quoi"), None);
    assert!(may_attempt(None, v("0.6.0"), start));
    assert!(!may_attempt(Some(last), v("0.6.0"), start + RETRY / 2));
    assert!(may_attempt(Some(last), v("0.6.0"), start + RETRY));
    assert!(may_attempt(Some(last), v("0.7.0"), start));
    // Horloge reculée : ne pas bloquer pour des années.
    assert!(may_attempt(Some(last), v("0.6.0"), Duration::ZERO));
}

#[test]
fn the_setting_survives_a_round_trip() {
    assert_eq!(Config::default().updates, Updates::Auto);
    for (text, wanted) in [
        ("auto", Updates::Auto),
        ("notify", Updates::Notify),
        ("off", Updates::Off),
    ] {
        let (config, warnings) = Config::parse(&format!("updates = {text}\nsound = false"));
        assert!(warnings.is_empty());
        assert_eq!((config.updates, config.sound), (wanted, false));
        assert_eq!(Config::parse(&config.serialize()).0, config);
    }
    // Une faute de frappe ne doit pas activer ce que l'utilisateur voulait couper.
    let (config, warnings) = Config::parse("updates = non");
    assert_eq!((config.updates, warnings.len()), (Updates::Notify, 1));
}
