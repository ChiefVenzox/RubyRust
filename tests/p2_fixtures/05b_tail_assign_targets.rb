def index_value()
  puts "index"
  0
end
def rhs_value()
  puts "rhs"
  42
end
def assign_index(a)
  a[index_value()] = rhs_value()
end
class Box
  def initialize()
    @v = 0
  end
  def v=(n)
    @v = n
    99
  end
  def v()
    @v
  end
end
def assign_field(b)
  b.v = rhs_value()
end
a = [1]
p(assign_index(a))
p(a)
b = Box.new
p(assign_field(b))
p(b.v())
