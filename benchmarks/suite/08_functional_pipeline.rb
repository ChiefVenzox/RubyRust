# Benchmark 08: Functional Enumerable Pipeline (`select` -> `map` -> `reject` -> `count`)
# Stresses range iteration, functional block combinators, and zero-closure loop fusion.

ROUNDS = 12
SPAN = 150_000

def run_pipeline(round_seed)
  filtered = (1..SPAN)
    .select { |x| ((x ^ round_seed) & 3) == 0 }
    .map do |x|
      v = (x * 2654435761) & 0x7fffffff
      if (v & 1) == 0
        v >> 3
      else
        (v >> 2) + round_seed
      end
    end
    .reject { |y| y % 7 == 0 }

  high_count = filtered.count { |z| z > 100_000_000 }
  has_exact = filtered.any? { |z| (z & 255) == 42 }
  all_non_neg = filtered.all? { |z| z >= 0 }

  bonus = if has_exact && all_non_neg
            high_count * 17
          else
            0
          end
  (filtered.sum & 0x3fffffff) + bonus
end

checksum = 0
r = 1
while r <= ROUNDS
  checksum = (checksum + run_pipeline(r * 13)) & 0x7fffffff
  r += 1
end

puts "pipeline_rounds=#{ROUNDS} span=#{SPAN} checksum=#{checksum}"
