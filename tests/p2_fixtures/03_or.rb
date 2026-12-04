def mark()
  puts "rhs"
  99
end
a = [1, 2, 3]
p(a.pop || mark())
p(a)
p(false || mark())
p(nil || 7)
p(0 || mark())
p("" || mark())
p(true || false)
p(false || true)
b = [false, true]
p(b.pop || mark())
p(b.pop || mark())
p(b)
