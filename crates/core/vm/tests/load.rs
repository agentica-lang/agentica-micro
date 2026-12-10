use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION};
use micro_testkit::agcb::Writer;
use micro_vm::Vm;

#[test]
fn an_adapter_loads_through_the_vm_and_gets_the_stable_code() {
    let good = Writer::new()
        .header(FORMAT_VERSION, AGENTICA_VERSION)
        .finish();
    assert!(Vm::load(&good).is_ok());

    let old = Writer::new().header(0, AGENTICA_VERSION).finish();
    let err = Vm::load(&old).err().expect("a refused file");
    assert_eq!(err.code().as_str(), "LOAD-FORMAT-VERSION");
}
