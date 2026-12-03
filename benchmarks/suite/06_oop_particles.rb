# Benchmark 06: Object-Oriented Particle Arena (10,000 Objects x 200 Frames = 2M Dispatches)
# Tests class instantiation, @ivar field reads/writes, and method call throughput.

class Particle
  def initialize(x, y, vx, vy, mass)
    @x = x
    @y = y
    @vx = vx
    @vy = vy
    @mass = mass
  end

  def step(dt)
    @vy -= 9.81 * dt
    @x += @vx * dt
    @y += @vy * dt

    if @x < -50.0
      @x = -50.0
      @vx = (0.0 - @vx) * 0.95
    elsif @x > 50.0
      @x = 50.0
      @vx = (0.0 - @vx) * 0.95
    end

    if @y < 0.0
      @y = 0.0
      @vy = (0.0 - @vy) * 0.92
    end
  end

  def kinetic_energy
    0.5 * @mass * (@vx * @vx + @vy * @vy)
  end
end

count = 10_000
particles = []
for i in 0...count
  fx = ((i % 100) - 50).to_f * 0.8
  fy = ((i / 100) + 1).to_f * 0.5
  vx = ((i % 17) - 8).to_f * 1.25
  vy = ((i % 13) - 3).to_f * 1.10
  mass = 1.0 + (i % 5).to_f * 0.25
  particles.push(Particle.new(fx, fy, vx, vy, mass))
end

for _frame in 0...200
  particles.each do |p|
    p.step(0.016)
  end
end

total_ke = 0.0
particles.each do |p|
  total_ke += p.kinetic_energy
end

puts "particles_ke = %.4f" % total_ke
