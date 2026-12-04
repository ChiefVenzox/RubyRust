class TokenBox
  def initialize(code)
    @code = code
  end
  def code()
    @code
  end
end

def maybe_box(flag)
  if flag
    TokenBox.new(77)
  end
end

def maybe_arr(flag)
  if flag
    [10, 20]
  end
end

b1 = maybe_box(true)
b2 = maybe_box(false)
p(b2)
p(b1 == nil)
p(b2 == nil)

p(maybe_arr(true))
p(maybe_arr(false))

p(false || [1, 2])
p(true && [3, 4])
p(nil || [5, 6])
p([7, 8] || 99)
