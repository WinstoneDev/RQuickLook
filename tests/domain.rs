use rquicklook::*;
#[test]
fn scenario_0() {
    assert!(preview(b"%PDF-1") == "Document PDF");
}
#[test]
fn scenario_1() {
    assert!(preview(b"a\0") == "Fichier binaire");
}
#[test]
fn scenario_2() {
    assert!(preview(b"\x1bSalut") == "Salut");
}
#[test]
fn scenario_3() {
    assert!(preview(&[65; 65537]).contains("limité"));
}
#[test]
fn scenario_4() {
    assert!(run(&[]).is_err());
}
