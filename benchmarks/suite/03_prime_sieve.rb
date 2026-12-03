# Benchmark 03: Sieve of Eratosthenes up to 5,000,000
# Tests heap array allocation, indexed boolean reads/writes, and branch prediction.

def count_primes(limit)
  is_prime = Array.new(limit + 1, true)
  is_prime[0] = false
  is_prime[1] = false

  p = 2
  while p * p <= limit
    if is_prime[p]
      multiple = p * p
      while multiple <= limit
        is_prime[multiple] = false
        multiple += p
      end
    end
    p += 1
  end

  count = 0
  i = 2
  while i <= limit
    count += 1 if is_prime[i]
    i += 1
  end
  count
end

primes = count_primes(5_000_000)
puts "primes(<=5000000) = #{primes}"
