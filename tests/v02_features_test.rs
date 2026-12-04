use rubyrust::cache::BinaryCache;
use rubyrust::codegen_rust::invoke_rustc;
use rubyrust::{eval_vm_capture, transpile_to_rust};
use std::fs;
use std::process::Command;

fn assert_v02_parity(name: &str, ruby_src: &str) {
    let (_val, vm_out) =
        eval_vm_capture(ruby_src).unwrap_or_else(|e| panic!("[{}] VM failed: {}", name, e));

    let rust_src = transpile_to_rust(ruby_src)
        .unwrap_or_else(|e| panic!("[{}] AOT codegen failed: {}", name, e));
    assert!(
        !rust_src.contains("unsafe "),
        "[{}] Generated Rust must contain zero unsafe blocks!",
        name
    );

    let cache_dir = format!("target/test-v02-cache-{}", name);
    let cache = BinaryCache::new(&cache_dir).unwrap();
    let (_, rs_path, bin_path, _) = cache.lookup_or_paths(&rust_src);
    fs::write(&rs_path, &rust_src).unwrap();
    invoke_rustc(&rs_path, &bin_path)
        .unwrap_or_else(|e| panic!("[{}] rustc failed:\n{}\nSource:\n{}", name, e, rust_src));
    let aot_proc = Command::new(&bin_path).output().unwrap();
    assert!(
        aot_proc.status.success(),
        "[{}] AOT binary exited non-zero: {}",
        name,
        String::from_utf8_lossy(&aot_proc.stderr)
    );
    let aot_out = String::from_utf8_lossy(&aot_proc.stdout).into_owned();

    assert_eq!(vm_out, aot_out, "[{}] VM vs AOT stdout mismatch!", name);

    if let Ok(cruby_proc) = Command::new("ruby").arg("-e").arg(ruby_src).output() {
        assert!(
            cruby_proc.status.success(),
            "[{}] CRuby exited non-zero: {}",
            name,
            String::from_utf8_lossy(&cruby_proc.stderr)
        );
        let raw_cruby = String::from_utf8_lossy(&cruby_proc.stdout).into_owned();
        // Ruby 3.4+ changed `Hash#inspect` spacing from `{"a"=>1}` (Ruby <=3.3) to `{"a" => 1}`.
        let spaced_hash_inspect = Command::new("ruby")
            .args(["-e", "p({\"a\"=>1})"])
            .output()
            .map(|o| o.stdout.as_slice() == b"{\"a\" => 1}\n")
            .unwrap_or(false);
        let cruby_out = if spaced_hash_inspect {
            raw_cruby.replace(" => ", "=>")
        } else {
            raw_cruby
        };
        assert_eq!(cruby_out, vm_out, "[{}] CRuby vs VM stdout mismatch!", name);
        assert_eq!(
            cruby_out, aot_out,
            "[{}] CRuby vs AOT stdout mismatch!",
            name
        );
    }
}

#[test]
fn test_hash_literals_methods_and_order_preservation() {
    let src = r##"
h = { "alpha" => 10, "beta" => 20, "gamma" => 30 }
h["beta"] = 25
h["delta"] = (h["delta"] || 0) + 40
missing = h["nonexistent"]
removed = h.delete("alpha")
puts "len=#{h.length} empty=#{h.empty?} has_b=#{h.key?("beta")} has_a=#{h.include?("alpha")}"
puts "fetch_hit=#{h.fetch("gamma", -1)} fetch_miss=#{h.fetch("zzz", 999)} removed=#{removed}"
p missing
p h.keys
p h.values
p h

h_sym = { host: "localhost", port: "8080" }
puts "#{h_sym[:host]}:#{h_sym[:port]}"

a = { 1 => 100, 2 => 200 }
b = { 2 => 200, 1 => 100 }
puts "eq=#{a == b}"
"##;
    assert_v02_parity("hash_ops", src);
}

#[test]
fn test_case_when_ranges_multi_patterns_and_tail_return() {
    let src = r##"
def classify_http(code)
  case code
  when 200, 201, 204
    "success"
  when 301..308
    "redirect"
  when 400...500
    "client_error"
  when 500..599 then "server_error"
  else
    "unknown"
  end
end

def grade_score(s)
  case
  when s >= 90
    "A"
  when s >= 80
    "B"
  when s >= 70
    "C"
  else
    "F"
  end
end

[200, 204, 302, 404, 499, 500, 102].each { |c| puts "#{c}:#{classify_http(c)}" }
[95, 82, 70, 55].each { |g| puts "#{g}:#{grade_score(g)}" }
"##;
    assert_v02_parity("case_when", src);
}

#[test]
fn test_enumerable_functional_blocks_and_fluent_chains() {
    let src = r##"
arr = (1..12).to_a
evens_sq = arr
  .select { |x| x.even? }
  .map { |x| x * x }

odds_kept = (1..10)
  .reject { |x| x % 3 == 0 }
  .map do |x|
    if x > 5
      x * 10
    else
      x + 100
    end
  end

p evens_sq
p odds_kept
puts "cnt=#{arr.count { |x| x > 7 }} cnt_val=#{[1, 2, 2, 3, 2].count(2)}"
puts "any=#{arr.any? { |x| x == 11 }} any_false=#{arr.any? { |x| x > 99 }}"
puts "all=#{arr.all? { |x| x > 0 }} all_false=#{arr.all? { |x| x < 12 }}"
puts "first=#{arr.first} last=#{arr.last}"
"##;
    assert_v02_parity("enumerable_blocks", src);
}

#[test]
fn test_cli_inline_eval_flag() {
    let exe = env!("CARGO_BIN_EXE_rubyrust");
    let snippet = "h = {\"x\" => 7}; puts((1..6).map { |i| i * h[\"x\"] }.sum)";

    let vm_out = Command::new(exe)
        .args(["-e", snippet])
        .output()
        .expect("failed to run rubyrust -e");
    assert!(vm_out.status.success());

    let aot_out = Command::new(exe)
        .args(["--aot", "-e", snippet])
        .output()
        .expect("failed to run rubyrust --aot -e");
    assert!(aot_out.status.success());

    assert_eq!(String::from_utf8_lossy(&vm_out.stdout).trim(), "147");
    assert_eq!(vm_out.stdout, aot_out.stdout);
}

#[test]
fn test_while_lt_dense_specialization_and_mutated_guard_safety() {
    let src = r##"
n = 4
dense = Array.new(n, "")
i = 0
while i < n
  dense[i] = "k_#{i}"
  i += 1
end

sparse = Array.new(n, "")
j = 0
while j < n
  j += 3
  sparse[j] = "s_#{j}"
end

p dense
p sparse
"##;
    assert_v02_parity("while_lt_bounds", src);
}
