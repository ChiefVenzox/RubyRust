//! Strict, uncached CRuby / VM / native AOT stdout parity for PR #1 P2 findings.
use rubyrust::codegen_rust::invoke_rustc;
use rubyrust::{eval_vm_capture, transpile_to_rust};
use std::{fs, process::Command};

fn assert_parity(name: &str, source: &str) {
    let ruby = std::env::var_os("RUBY").unwrap_or_else(|| "ruby".into());
    let engine = Command::new(&ruby)
        .args(["-e", "print RUBY_ENGINE"])
        .output()
        .expect("CRuby required: set RUBY to its executable");
    assert!(engine.status.success(), "CRuby engine check failed");
    assert_eq!(engine.stdout.as_slice(), b"ruby", "Reference must be CRuby");
    let reference = Command::new(&ruby)
        .args(["-e", source])
        .output()
        .expect("CRuby execution failed");
    assert!(
        reference.status.success(),
        "{name}: CRuby failed: {}",
        String::from_utf8_lossy(&reference.stderr)
    );
    let (_value, vm) = eval_vm_capture(source).unwrap_or_else(|e| panic!("{name}: VM error: {e}"));
    // Compile and execute even if VM stdout differs; report both mismatches together.
    let generated =
        transpile_to_rust(source).unwrap_or_else(|e| panic!("{name}: codegen error: {e}"));
    let dir = std::env::temp_dir().join(format!("rubyrust-p2-{}-{name}", std::process::id()));
    fs::create_dir(&dir).expect("fresh test directory required");
    let src = dir.join("generated.rs");
    let exe = dir.join(if cfg!(windows) {
        "generated.exe"
    } else {
        "generated"
    });
    fs::write(&src, generated).unwrap();
    invoke_rustc(&src, &exe)
        .unwrap_or_else(|e| panic!("{name}: native build failed: {e}; evidence: {dir:?}"));
    let native = Command::new(&exe)
        .output()
        .expect("native process could not start");
    assert!(
        native.status.success(),
        "{name}: native exit {:?}, stderr: {}, evidence: {dir:?}",
        native.status.code(),
        String::from_utf8_lossy(&native.stderr)
    );
    assert!(
        vm.as_bytes() == reference.stdout.as_slice() && native.stdout == reference.stdout,
        "{name}: exact stdout mismatch\nCRuby: {:?}\nVM: {:?}\nAOT: {:?}\nevidence: {dir:?}",
        String::from_utf8_lossy(&reference.stdout),
        vm,
        String::from_utf8_lossy(&native.stdout)
    );
    fs::remove_dir_all(dir).unwrap();
}
macro_rules! regression {
    ($name:ident, $file:literal) => {
        #[test]
        fn $name() {
            assert_parity(stringify!($name), include_str!($file));
        }
    };
}
regression!(p2_01_output_order, "p2_fixtures/01_stdout.rb");
regression!(p2_02_and_value, "p2_fixtures/02_and.rb");
regression!(p2_03_or_once, "p2_fixtures/03_or.rb");
regression!(p2_04_array_gap_alias, "p2_fixtures/04_array_gap.rb");
regression!(
    p2_04_array_gap_parameter,
    "p2_fixtures/04b_array_gap_param.rb"
);
regression!(
    p2_04_array_gap_scalar_types,
    "p2_fixtures/04c_array_gap_types.rb"
);
regression!(p2_05_tail_local_and_ivar, "p2_fixtures/05_tail_assign.rb");
regression!(
    p2_05_tail_index_and_setter,
    "p2_fixtures/05b_tail_assign_targets.rb"
);
regression!(p2_06_tail_branches, "p2_fixtures/06_tail_if.rb");
regression!(p2_06_tail_method, "p2_fixtures/06b_tail_if_method.rb");
regression!(
    p2_04_array_gap_aggregates,
    "p2_fixtures/04d_array_gap_aggregates.rb"
);
regression!(
    p2_06_nullable_and_logical_aggregates,
    "p2_fixtures/06c_nullable_and_logical_aggregates.rb"
);
