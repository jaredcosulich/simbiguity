/** Cloth and rope presets, by the scene number physics_new_cloth_scene takes. */
export const CLOTH_SCENES = Object.freeze({ curtain: 0, rope: 1, tablecloth: 2, flag: 3 });

export async function loadPhysics(source) {
  let instance;
  if (source instanceof Uint8Array || source instanceof ArrayBuffer) {
    const res = await WebAssembly.instantiate(source, {});
    instance = res.instance;
  } else {
    const response = typeof source === "string" || source instanceof URL ? fetch(source) : source;
    if (WebAssembly.instantiateStreaming) {
      try {
        const res = await WebAssembly.instantiateStreaming(response, {});
        instance = res.instance;
      } catch (e) {
        const r = await Promise.resolve(response);
        const res = await WebAssembly.instantiate(await r.arrayBuffer(), {});
        instance = res.instance;
      }
    } else {
      const r = await Promise.resolve(response);
      const res = await WebAssembly.instantiate(await r.arrayBuffer(), {});
      instance = res.instance;
    }
  }
  const w = instance.exports;
  const utf8 = new TextDecoder();
  const bytes = (ptr, len) => new Uint8Array(w.memory.buffer, ptr, len);
  const f64s = (ptr, len) => new Float64Array(w.memory.buffer, ptr, len);
  const u32s = (ptr, len) => new Uint32Array(w.memory.buffer, ptr, len);
  const str = (ptr, len) => utf8.decode(bytes(ptr, len));
  function check(status) {
    if (status < 0) {
      throw new Error(`Physics Error: ${str(w.physics_last_error_ptr(), w.physics_last_error_len())}`);
    }
    return status;
  }
  class Physics {
    constructor(preset = "pendulum", offset = 1e-9, m=1, k=100, c=0.2, f0=1, omega=10) {
      if (preset === "spring") this.handle = check(w.physics_new_spring_mass());
      else if (preset === "projectile") this.handle = check(w.physics_new_projectile());
      else if (preset === "chain") this.handle = check(w.physics_new_chain());
      else if (preset === "double_pendulum") this.handle = check(w.physics_new_double_pendulum(offset));
      else if (preset === "cradle") this.handle = check(w.physics_new_cradle());
      else if (preset === "ball_pit") this.handle = check(w.physics_new_ball_pit(300));
      else if (preset === "sliding_block") this.handle = check(w.physics_new_sliding_block());
      else if (preset === "orbit") this.handle = check(w.physics_new_orbit());
      else if (preset === "binary") this.handle = check(w.physics_new_binary());
      else if (preset === "figure_eight") this.handle = check(w.physics_new_figure_eight());
      else if (preset === "cloth") this.handle = check(w.physics_new_cloth(20));
      else if (preset in CLOTH_SCENES) this.handle = check(w.physics_new_cloth_scene(CLOTH_SCENES[preset]));
      else if (preset === "driven_oscillator") this.handle = check(w.physics_new_driven_oscillator(m, k, c, f0, omega));
      else this.handle = check(w.physics_new_pendulum());
    }
    setDrivenOscillatorOmega(omega) { check(w.physics_set_driven_oscillator_omega(this.handle, omega)); }
    setDrivenOscillatorC(c) { check(w.physics_set_driven_oscillator_c(this.handle, c)); }
    setIntegrator(method) { 
        let m = 0;
        if (method === "symplectic_euler" || method === "symplectic") m = 1;
        else if (method === "explicit_euler" || method === "explicit") m = 2;
        check(w.physics_set_integrator(this.handle, m)); 
    }
    setTimeScale(s) { check(w.physics_set_time_scale(this.handle, s)); }
    /** A breeze of `speed` m/s through the cloth (along +z), from the next step. */
    setWind(speed) { check(w.physics_set_wind(this.handle, speed)); }
    setRestitution(r) { check(w.physics_set_restitution(this.handle, r)); }
    setFriction(f) { check(w.physics_set_friction(this.handle, f)); }
    step(dt) { check(w.physics_advance(this.handle, dt)); }
    getEnergy() {
      const raw = Array.from(f64s(w.physics_results_ptr(this.handle), 4));
      return { kinetic: raw[0], potential_gravity: raw[1], potential_spring: raw[2], total: raw[3] };
    }
    getMomentum() { return w.physics_momentum(this.handle); }
    getTime() { return w.physics_time(this.handle); }
    getStepTimeMs() { return w.physics_step_time_ms(this.handle); }
    getParticleCount() { return w.physics_particle_count(this.handle); }
    getPositions() { 
       const c = this.getParticleCount();
       return Array.from(f64s(w.physics_positions_ptr(this.handle), c * 3));
    }
    getMeshCount() { return w.physics_mesh_count(this.handle); }
    getMeshVertices(i) {
        const len = w.physics_mesh_vertices_len(this.handle, i);
        return new Float32Array(w.memory.buffer, w.physics_mesh_vertices_ptr(this.handle, i), len);
    }
    getMeshIndices(i) {
        const len = w.physics_mesh_indices_len(this.handle, i);
        return new Uint32Array(w.memory.buffer, w.physics_mesh_indices_ptr(this.handle, i), len);
    }
    getMeshSurface(i) {
        if (typeof w.physics_mesh_surface_len !== "function") return null;
        const len = w.physics_mesh_surface_len(this.handle, i);
        return len > 0 ? new Float32Array(w.memory.buffer, w.physics_mesh_surface_ptr(this.handle, i), len) : null;
    }
    getTextureCount() {
        return typeof w.physics_texture_count === "function" ? w.physics_texture_count(this.handle) : 0;
    }
    getTexture(i) {
        const width = w.physics_texture_width(this.handle, i);
        const height = w.physics_texture_height(this.handle, i);
        const srgb = w.physics_texture_srgb(this.handle, i) !== 0;
        const len = w.physics_texture_pixels_len(this.handle, i);
        return { id: i, width, height, srgb, pixels: new Uint8Array(w.memory.buffer, w.physics_texture_pixels_ptr(this.handle, i), len).slice() };
    }
    encode(width, height) { 
        const len = check(w.physics_encode(this.handle, width, height)); 
        return u32s(w.physics_commands_ptr(this.handle), len);
    }
    free() { check(w.physics_free(this.handle)); }
  }
  return { Physics, exports: w };
}
