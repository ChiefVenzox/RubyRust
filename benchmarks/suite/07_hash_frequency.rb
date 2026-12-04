# Benchmark 07: Hash Frequency Counting & Case-When Analytics (600,000 Hash Ops)
# Stresses insertion-ordered Hash lookup/update (`h[k] = (h[k] || 0) + 1`),
# `Hash#fetch`, `Hash#key?`, `Hash#keys`, and `case / when` range classification.

N = 300_000
BUCKETS = 2048

vocab = Array.new(BUCKETS, "")
i = 0
while i < BUCKETS
  vocab[i] = "tok_#{i}"
  i += 1
end

counts = {}
seed = 13374242

step = 0
while step < N
  seed = (seed * 1103515245 + 12345) & 0x7fffffff
  idx = (seed >> 11) & 2047
  w = vocab[idx]
  counts[w] = (counts[w] || 0) + 1
  step += 1
end

top_count = 0
tier_score = 0
keys = counts.keys
k_idx = 0
while k_idx < keys.length
  k = keys[k_idx]
  c = counts.fetch(k, 0)
  if c > top_count
    top_count = c
  end
  weight = case c
           when 175..1000000
             c * 5
           when 150..174
             c * 3
           when 125..149
             c * 2
           else
             c
           end
  tier_score += weight
  k_idx += 1
end

probe_hits = 0
p_idx = 0
while p_idx < BUCKETS
  pk = vocab[p_idx]
  if counts.key?(pk)
    probe_hits += counts[pk]
  end
  p_idx += 1
end

puts "unique=#{counts.length} top=#{top_count} hits=#{probe_hits} score=#{tier_score}"
