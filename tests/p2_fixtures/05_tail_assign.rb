def rhs()
  puts "rhs"
  42
end
def assigned()
  x = rhs()
end
class Counter
  def initialize()
    @value = 0
  end
  def rhs_value()
    puts "method rhs"
    43
  end
  def set_value()
    @value = rhs_value()
  end
  def value()
    @value
  end
end
p(assigned())
c = Counter.new
p(c.set_value())
p(c.value())
