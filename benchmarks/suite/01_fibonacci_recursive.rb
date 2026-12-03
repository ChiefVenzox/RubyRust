# Benchmark 01: Recursive Fibonacci — Call-Frame & Function Dispatch Stress Test
# Evaluates 29,860,703 recursive calls for fib(35).

def fib(n)
  return n if n < 2
  fib(n - 1) + fib(n - 2)
end

result = fib(35)
puts "fib(35) = #{result}"
