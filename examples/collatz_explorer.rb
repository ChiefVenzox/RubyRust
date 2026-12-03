# Longest Collatz Chain Explorer under 100,000

def collatz_length(start)
  n = start
  steps = 0
  while n > 1
    if (n & 1) == 0
      n = n >> 1
    else
      n = 3 * n + 1
    end
    steps += 1
  end
  steps
end

best_num = 1
best_len = 0

for candidate in 1..100_000
  len = collatz_length(candidate)
  if len > best_len
    best_len = len
    best_num = candidate
  end
end

puts "Longest Collatz chain <= 100,000: start=#{best_num}, length=#{best_len}"
