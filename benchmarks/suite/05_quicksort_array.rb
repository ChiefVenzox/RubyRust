# Benchmark 05: In-Place Quicksort on 250,000 Pseudo-Random Integers
# Tests recursive divide-and-conquer, in-place array swaps, and integer branching.

def quicksort(arr, lo, hi)
  if lo < hi
    pivot = arr[(lo + hi) / 2]
    i = lo
    j = hi
    while i <= j
      while arr[i] < pivot
        i += 1
      end
      while arr[j] > pivot
        j -= 1
      end
      if i <= j
        tmp = arr[i]
        arr[i] = arr[j]
        arr[j] = tmp
        i += 1
        j -= 1
      end
    end
    quicksort(arr, lo, j) if lo < j
    quicksort(arr, i, hi) if i < hi
  end
end

n = 250_000
data = Array.new(n, 0)
seed = 123_456_789
for idx in 0...n
  seed = (seed * 1_103_515_245 + 12_345) & 0x7fffffff
  data[idx] = seed
end

quicksort(data, 0, n - 1)

checksum = (data[0] ^ data[n / 2] ^ data[n - 1])
puts "quicksort(250k) = #{checksum}"
