def mark()
  puts "rhs"
  9
end
p(1 && 2)
p(false && mark())
p(nil && mark())
p(0 && mark())
p(true && "yes")
p("" && 5)
p(1 && nil)
p(true && false)
p(false && true)
