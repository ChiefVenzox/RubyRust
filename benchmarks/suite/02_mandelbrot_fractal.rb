# Benchmark 02: Mandelbrot Escape-Time Fractal (600x600, max_iter=256)
# Intensive 64-bit IEEE-754 floating-point arithmetic & tight inner loops.

def mandelbrot_checksum(size, max_iter)
  total = 0
  size_f = size.to_f

  for py in 0...size
    ci = (2.0 * py.to_f / size_f) - 1.0
    for px in 0...size
      cr = (2.0 * px.to_f / size_f) - 1.5
      zr = 0.0
      zi = 0.0
      iter = 0

      while iter < max_iter
        zr2 = zr * zr
        zi2 = zi * zi
        break if zr2 + zi2 > 4.0
        zi = 2.0 * zr * zi + ci
        zr = zr2 - zi2 + cr
        iter += 1
      end

      total += iter
    end
  end

  total
end

checksum = mandelbrot_checksum(400, 256)
puts "mandelbrot(400x400) = #{checksum}"
