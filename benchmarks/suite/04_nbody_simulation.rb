# Benchmark 04: N-Body Planetary Physics Simulation (300,000 timesteps)
# Symplectic integrator modeling Sun, Jupiter, Saturn, Uranus, and Neptune.

PI = 3.141592653589793
SOLAR_MASS = 4.0 * PI * PI
DAYS_PER_YEAR = 365.24

class Body
  attr_accessor :x, :y, :z, :vx, :vy, :vz, :mass

  def initialize(x, y, z, vx, vy, vz, mass)
    @x = x
    @y = y
    @z = z
    @vx = vx
    @vy = vy
    @vz = vz
    @mass = mass
  end
end

def offset_momentum(bodies)
  px = 0.0
  py = 0.0
  pz = 0.0
  n = bodies.length
  for i in 0...n
    b = bodies[i]
    px += b.vx * b.mass
    py += b.vy * b.mass
    pz += b.vz * b.mass
  end
  sun = bodies[0]
  sun.vx = (0.0 - px) / SOLAR_MASS
  sun.vy = (0.0 - py) / SOLAR_MASS
  sun.vz = (0.0 - pz) / SOLAR_MASS
end

def total_energy(bodies)
  e = 0.0
  n = bodies.length
  for i in 0...n
    bi = bodies[i]
    e += 0.5 * bi.mass * (bi.vx * bi.vx + bi.vy * bi.vy + bi.vz * bi.vz)
    j = i + 1
    while j < n
      bj = bodies[j]
      dx = bi.x - bj.x
      dy = bi.y - bj.y
      dz = bi.z - bj.z
      dist = Math.sqrt(dx * dx + dy * dy + dz * dz)
      e -= (bi.mass * bj.mass) / dist
      j += 1
    end
  end
  e
end

def advance_system(bodies, dt, steps)
  n = bodies.length
  for _step in 0...steps
    for i in 0...n
      bi = bodies[i]
      j = i + 1
      while j < n
        bj = bodies[j]
        dx = bi.x - bj.x
        dy = bi.y - bj.y
        dz = bi.z - bj.z
        d2 = dx * dx + dy * dy + dz * dz
        dist = Math.sqrt(d2)
        mag = dt / (d2 * dist)

        bm_j = bj.mass * mag
        bm_i = bi.mass * mag

        bi.vx = bi.vx - dx * bm_j
        bi.vy = bi.vy - dy * bm_j
        bi.vz = bi.vz - dz * bm_j

        bj.vx = bj.vx + dx * bm_i
        bj.vy = bj.vy + dy * bm_i
        bj.vz = bj.vz + dz * bm_i
        j += 1
      end
    end

    for i in 0...n
      b = bodies[i]
      b.x = b.x + dt * b.vx
      b.y = b.y + dt * b.vy
      b.z = b.z + dt * b.vz
    end
  end
end

bodies = [
  Body.new(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, SOLAR_MASS),
  Body.new(
    4.84143144246472090e+00,
    -1.16032004402742839e+00,
    -1.03622044471123109e-01,
    1.66007664274403694e-03 * DAYS_PER_YEAR,
    7.69901118419740425e-03 * DAYS_PER_YEAR,
    -6.90460016972063023e-05 * DAYS_PER_YEAR,
    9.54791938424326609e-04 * SOLAR_MASS
  ),
  Body.new(
    8.34336671824457987e+00,
    4.12479856412430479e+00,
    -4.03523417114321381e-01,
    -2.76742510726862411e-03 * DAYS_PER_YEAR,
    4.99852801234917238e-03 * DAYS_PER_YEAR,
    2.30417297573763929e-05 * DAYS_PER_YEAR,
    2.85885980666130812e-04 * SOLAR_MASS
  ),
  Body.new(
    1.28943695621391310e+01,
    -1.51111514016986312e+01,
    -2.23307578892655734e-01,
    2.96460137564761618e-03 * DAYS_PER_YEAR,
    2.37847173959480950e-03 * DAYS_PER_YEAR,
    -2.96589568540237556e-05 * DAYS_PER_YEAR,
    4.36624404335156298e-05 * SOLAR_MASS
  ),
  Body.new(
    1.53796971148509165e+01,
    -2.59193146099879641e+01,
    1.79258772950371181e-01,
    2.68067772490389322e-03 * DAYS_PER_YEAR,
    1.62824170038242295e-03 * DAYS_PER_YEAR,
    -9.51592254519715870e-05 * DAYS_PER_YEAR,
    5.15138902046611451e-05 * SOLAR_MASS
  )
]

offset_momentum(bodies)
e0 = total_energy(bodies)
advance_system(bodies, 0.01, 200_000)
e1 = total_energy(bodies)
puts "nbody = %.9f -> %.9f" % [e0, e1]
