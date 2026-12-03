def positive(n)
  if n > 0
    n
  end
end
def branches(n)
  if n > 1
    x = 10
  elsif n == 1
    20
  end
end
def nested(n)
  if n > 0
    if n > 1
      n
    end
  else
    0
  end
end
def bare(n)
  if n > 0
    return
  end
  5
end
p(positive(5))
p(positive(0))
p(branches(2))
p(branches(1))
p(branches(0))
p(nested(2))
p(nested(1))
p(nested(0))
p(bare(1))
p(bare(0))
