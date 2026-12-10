use micro_vm::{Code, Vm};

#[test]
fn load_goes_through_the_format_and_reports_its_code() {
    assert_eq!(
        Vm::load(b"nope").err().map(|e| e.code()),
        Some(Code::LoadBadMagic)
    );
}
