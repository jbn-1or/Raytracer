struct Params {
    width: u32,
    height: u32,
    first_sample: u32,
    num_samples: u32,
    depth: u32,
    seed_low: u32,
    seed_high: u32,
    rr_depth: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> accumulation: array<vec4<f32>>;

const PI = 3.14159265359f;
const EPS = 0.00001f;
const FAR = 1e20f;
const WHITE = vec3<f32>(0.73);
const CENTER = vec3<f32>(-0.3, 0.48, -0.2);
const LIGHT = vec3<f32>(0.0, 1.99, 0.0);
const EMISSION = vec3<f32>(15.0);

var<private> rng: u32;

fn hash32(x: u32) -> u32 {
    let s = x * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn random() -> f32 {
    rng += 0x9e3779b9u;
    return f32(hash32(rng) >> 8u) * (1.0 / 16777216.0);
}

struct Hit {
    t: f32,
    normal: vec3<f32>,
    albedo: vec3<f32>,
    emissive: bool,
}

fn quad(hit: ptr<function, Hit>, o: vec3<f32>, d: vec3<f32>,
        center: vec3<f32>, axis: vec3<f32>, half_size: f32,
        albedo: vec3<f32>, emissive: bool) {
    let denom = dot(d, axis);
    if abs(denom) < 1e-8 { return; }
    let t = dot(center - o, axis) / denom;
    if t <= EPS || t >= (*hit).t { return; }
    if all(abs(o + t * d - center) <= vec3<f32>(half_size)) {
        *hit = Hit(t, -sign(denom) * axis, albedo, emissive);
    }
}

fn sphere_distance(o: vec3<f32>, d: vec3<f32>) -> f32 {
    let v = CENTER - o;
    let b = dot(v, d);
    let disc = b * b - dot(v, v) + 0.48 * 0.48;
    if disc < 0.0 { return FAR; }
    let root = sqrt(disc);
    if b - root > EPS { return b - root; }
    if b + root > EPS { return b + root; }
    return FAR;
}

fn intersect(o: vec3<f32>, d: vec3<f32>) -> Hit {
    let x = vec3<f32>(1.0, 0.0, 0.0);
    let y = vec3<f32>(0.0, 1.0, 0.0);
    let z = vec3<f32>(0.0, 0.0, 1.0);
    var hit = Hit(FAR, vec3<f32>(0.0), WHITE, false);
    quad(&hit, o, d, vec3<f32>(0.0), y, 1.0, WHITE, false);
    quad(&hit, o, d, 2.0 * y, y, 1.0, WHITE, false);
    quad(&hit, o, d, y - z, z, 1.0, WHITE, false);
    quad(&hit, o, d, y - x, x, 1.0, vec3<f32>(0.65, 0.05, 0.05), false);
    quad(&hit, o, d, y + x, x, 1.0, vec3<f32>(0.12, 0.45, 0.15), false);
    quad(&hit, o, d, LIGHT, y, 0.2, EMISSION, true);
    let t = sphere_distance(o, d);
    if t < hit.t {
        hit = Hit(t, normalize(o + t * d - CENTER), WHITE, false);
    }
    return hit;
}

fn light_pdf(dist2: f32, wi: vec3<f32>) -> f32 {
    return dist2 / (0.16 * max(abs(wi.y), 1e-10));
}

fn power_weight(a: f32, b: f32) -> f32 {
    return a * a / (a * a + b * b);
}

fn direct(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let x = random() * 0.4 - 0.2;
    let z = random() * 0.4 - 0.2;
    let delta = LIGHT + vec3<f32>(x, 0.0, z) - p;
    let dist2 = dot(delta, delta);
    let dist = sqrt(dist2);
    let wi = delta / dist;
    let cosine = dot(n, wi);
    // Only the sphere can block a segment inside the convex room.
    if cosine <= 0.0 || sphere_distance(p, wi) < dist - EPS {
        return vec3<f32>(0.0);
    }
    let pdf = light_pdf(dist2, wi);
    return EMISSION * (cosine / (PI * pdf)) * power_weight(pdf, cosine / PI);
}

fn cosine_direction(n: vec3<f32>) -> vec3<f32> {
    let u = random();
    let phi = 2.0 * PI * random();
    let axis = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.x) > 0.9);
    let tangent = normalize(cross(axis, n));
    return sqrt(1.0 - u) * n + sqrt(u) * (cos(phi) * tangent + sin(phi) * cross(n, tangent));
}

fn trace(pixel: vec2<u32>) -> vec3<f32> {
    let jx = random();
    let jy = random();
    let size = vec2<f32>(f32(params.width), f32(params.height));
    let screen = (2.0 * (vec2<f32>(pixel) + vec2<f32>(jx, jy)) - size) / size.y;
    var o = vec3<f32>(0.0, 1.0, 3.8);
    var d = normalize(vec3<f32>(screen.x, -screen.y, -1.0 / tan(PI / 9.0)));
    var beta = vec3<f32>(1.0);
    var radiance = vec3<f32>(0.0);
    var previous_pdf = 0.0f;
    for (var bounce = 0u; bounce < params.depth; bounce++) {
        let hit = intersect(o, d);
        if hit.t == FAR { break; }
        if hit.emissive {
            let weight = select(power_weight(previous_pdf, light_pdf(hit.t * hit.t, d)), 1.0, bounce == 0u);
            radiance += beta * EMISSION * weight;
            break;
        }
        if bounce + 1u == params.depth { break; }
        o = o + hit.t * d + EPS * hit.normal;
        beta *= hit.albedo;
        radiance += beta * direct(o, hit.normal);
        if params.rr_depth > 0u && bounce + 1u >= params.rr_depth {
            let survival = clamp(max(beta.x, max(beta.y, beta.z)), 0.05, 0.95);
            if random() >= survival { break; }
            beta = beta / survival;
        }
        d = cosine_direction(hit.normal);
        previous_pdf = max(dot(hit.normal, d), 0.0) / PI;
    }
    return radiance;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.width || id.y >= params.height { return; }
    let index = id.y * params.width + id.x;
    let key = hash32(hash32(index ^ params.seed_low) ^ params.seed_high);
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < params.num_samples; i++) {
        rng = hash32(key ^ (params.first_sample + i));
        sum += trace(id.xy);
    }
    accumulation[index] += vec4<f32>(sum, 0.0);
}
