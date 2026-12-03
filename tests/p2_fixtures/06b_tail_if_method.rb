class Choice
  def pick(n)
    if n > 0
      n
    elsif n == 0
      false
    end
  end
end
c = Choice.new
p(c.pick(3))
p(c.pick(0))
p(c.pick(-1))
