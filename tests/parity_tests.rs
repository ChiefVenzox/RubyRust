use rubyrust::cache::BinaryCache;
use rubyrust::codegen_rust::invoke_rustc;
use rubyrust::{eval_vm_capture, transpile_to_rust};
use std::fs;
use std::process::Command;

fn assert_all_engines_match(name: &str, ruby_src: &str) {
    // 1. Run on RubyRust VM
    let (_val, vm_out) =
        eval_vm_capture(ruby_src).unwrap_or_else(|e| panic!("[{}] VM failed: {}", name, e));

    // 2. Compile & Run via RubyRust AOT Native
    let rust_src = transpile_to_rust(ruby_src)
        .unwrap_or_else(|e| panic!("[{}] AOT codegen failed: {}", name, e));
    let cache_dir = format!("target/test-cache-{}", name);
    let cache = BinaryCache::new(&cache_dir).unwrap();
    let (_, rs_path, bin_path, _) = cache.lookup_or_paths(&rust_src);
    fs::write(&rs_path, &rust_src).unwrap();
    invoke_rustc(&rs_path, &bin_path)
        .unwrap_or_else(|e| panic!("[{}] rustc failed:\n{}\nSource:\n{}", name, e, rust_src));
    let aot_proc = Command::new(&bin_path).output().unwrap();
    assert!(
        aot_proc.status.success(),
        "[{}] AOT binary exited non-zero",
        name
    );
    let aot_out = String::from_utf8_lossy(&aot_proc.stdout).into_owned();

    assert_eq!(
        vm_out.trim(),
        aot_out.trim(),
        "[{}] VM vs AOT mismatch!",
        name
    );

    // 3. If system `ruby` (CRuby) is installed, assert bit-for-bit parity with CRuby too
    if let Ok(cruby_proc) = Command::new("ruby").arg("-e").arg(ruby_src).output() {
        if cruby_proc.status.success() {
            let cruby_out = String::from_utf8_lossy(&cruby_proc.stdout).into_owned();
            assert_eq!(
                cruby_out.trim(),
                vm_out.trim(),
                "[{}] CRuby vs VM mismatch!",
                name
            );
            assert_eq!(
                cruby_out.trim(),
                aot_out.trim(),
                "[{}] CRuby vs AOT mismatch!",
                name
            );
        }
    }
}

#[test]
fn test_ruby_floor_div_and_modulo_parity() {
    let src = r#"
puts(-7 / 2)
puts(-7 % 2)
puts(7 / -2)
puts(7 % -2)
puts(-8 / 2)
puts(-8 % 2)
"#;
    assert_all_engines_match("floor_div_mod", src);
}

#[test]
fn test_vm_unicode_string_indices() {
    let src = r#"
s = "Aé🙂Z"
i = 1
puts s[i]
puts s[i + 1]
puts s[-1]
puts s[-4]
puts s[4]
puts s[-5]
"#;
    let (_, output) = eval_vm_capture(src).unwrap();
    assert_eq!(output, "é\n🙂\nZ\nA\n\n\n");
}

#[test]
fn test_string_index_parity() {
    let src = r#"
s = "Aé🙂Z"
i = 1
puts s[i]
puts s[i + 1]
puts s[-1]
puts s[-4]
puts(s[i] == "é")
puts(s[-2] == "🙂")
puts(s[-1] != "🙂")
puts(s[99] == "Z")
a = "abc"
puts(a[0] == "a")
puts(a[-1] == "c")
puts(a[3] != "a")
puts(a[-4] == "a")
puts(a[-9223372036854775807 - 1] == "a")
"#;
    assert_all_engines_match("unicode_string_indices", src);
}

#[test]
fn test_implicit_returns_and_recursion() {
    let src = r#"
def fib_branch(n)
  if n < 2
    n
  else
    fib_branch(n - 1) + fib_branch(n - 2)
  end
end

def gcd(a, b)
  while b != 0
    t = a % b
    a = b
    b = t
  end
  a
end

puts "fib12=#{fib_branch(12)} gcd=#{gcd(1071, 462)}"
"#;
    assert_all_engines_match("implicit_ret_rec", src);
}

#[test]
fn test_arrays_loops_and_iterators() {
    let src = r#"
arr = []
5.times do |i|
  arr.push((i + 1) * 10)
end

sum = 0
arr.each do |v|
  next if v == 20
  sum += v
  break if v == 40
end

puts "len=#{arr.length} last=#{arr[-1]} sum=#{sum} total=#{arr.sum}"
"#;
    assert_all_engines_match("arrays_iterators", src);
}

#[test]
fn test_classes_attr_accessor_and_methods() {
    let src = r#"
class Counter
  attr_accessor :value

  def initialize(start)
    @value = start
  end

  def bump(step = 1)
    @value += step
    @value
  end
end

c = Counter.new(10)
c.bump
c.bump(5)
c.value = c.value * 2
puts "counter=#{c.value}"
"#;
    assert_all_engines_match("classes_oop", src);
}

#[test]
fn test_examples_parity() {
    for (tag, path) in [
        ("ex_hello", "examples/hello_rubyrust.rb"),
        ("ex_collatz", "examples/collatz_explorer.rb"),
        ("ex_sphere", "examples/ray_sphere_ascii.rb"),
    ] {
        let src = fs::read_to_string(path).unwrap();
        assert_all_engines_match(tag, &src);
    }
}
