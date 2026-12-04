class Item
  def initialize(n)
    @n = n
  end
  def n()
    @n
  end
end

items = [Item.new(10)]
items[3] = Item.new(40)
puts items.length
p(items[1])
p(items[2])
puts items[0].n
puts items[3].n

nested = [[1, 2]]
nested[2] = [3, 4]
p(nested)
p(nested[1])
