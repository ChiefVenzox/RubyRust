# Benchmark 09: Positive and negative indexing into a long String.
# Exercises UTF-8 character traversal and repeated single-character extraction.

TEXT = "abcdefghijklmnopqrstuvwxyz" * 40
SIZE = 1040
ITERATIONS = 200_000

hits = 0
i = 0
while i < ITERATIONS
  idx = (i * 73) % SIZE
  hits += 1 if TEXT[idx] == "e"
  hits += 1 if TEXT[-idx - 1] == "a"
  i += 1
end

puts "string_index(#{ITERATIONS}) = #{hits}"
