def extend_array(a, i)
  a[i] = 7
end
a = [2]
p(extend_array(a, 3))
p(a)
p(a.length)
p(a[1])
p(a[2])
