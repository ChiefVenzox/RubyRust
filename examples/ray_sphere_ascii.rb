# ASCII Sphere Raycaster in pure Ruby (runs on CRuby, RubyRust VM, and RubyRust AOT)

SHADES = " .:-=+*#%@"

def render_sphere(width, height)
  lx = -0.57735
  ly = -0.57735
  lz = 0.57735

  for row in 0...height
    ny = ((row.to_f / height.to_f) * 2.0 - 1.0) * 1.15
    line = ""
    for col in 0...width
      nx = ((col.to_f / width.to_f) * 2.0 - 1.0) * 1.15
      r2 = nx * nx + ny * ny
      if r2 <= 1.0
        nz = Math.sqrt(1.0 - r2)
        diff = nx * lx + ny * ly + nz * lz
        diff = 0.0 if diff < 0.0
        idx = (diff * 9.0).to_i
        idx = 9 if idx > 9
        line = line + SHADES[idx]
      else
        line = line + " "
      end
    end
    puts line
  end
end

render_sphere(44, 20)
