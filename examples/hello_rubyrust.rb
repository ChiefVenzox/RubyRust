# Quick-start showcase for RubyRust (runs identically on CRuby, RubyRust VM, and RubyRust AOT)

class Vector3
  attr_accessor :x, :y, :z

  def initialize(x, y, z)
    @x = x
    @y = y
    @z = z
  end

  def dot(other)
    @x * other.x + @y * other.y + @z * other.z
  end

  def magnitude
    Math.sqrt(dot(self))
  end
end

a = Vector3.new(3.0, 4.0, 12.0)
b = Vector3.new(1.0, 2.0, 2.0)

puts "Vector |a|   = %.2f" % a.magnitude
puts "Vector a · b = %.2f" % a.dot(b)
