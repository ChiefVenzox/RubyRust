# Benchmark 10: Dense indexed writes followed by repeated reads.
# Exercises array value specialization and safe alias-preserving access.

SIZE = 200_000
READS = 500_000

data = Array.new(SIZE, 0)
i = 0
while i < SIZE
  data[i] = (i * 1_103_515_245 + 12_345) & 0x7fffffff
  i += 1
end

checksum = 0
i = 0
while i < READS
  idx = (i * 97) % SIZE
  checksum = (checksum + data[idx]) & 0x7fffffff
  i += 1
end

puts "dense_array(#{SIZE},#{READS}) = #{checksum}"
