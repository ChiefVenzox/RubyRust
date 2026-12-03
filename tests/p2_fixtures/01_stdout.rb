def inside()
  print "in"
  puts "side"
end
class Printer
  def speak()
    puts "method"
  end
end
puts "before"
inside()
Printer.new.speak()
print "after"
puts "!"
