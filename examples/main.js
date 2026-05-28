// ESM loader for the wasm-pack `web` bundle.
// Build with: wasm-pack build --target web --out-dir examples/pkg
import init, { Engine } from "./pkg/vapor.js";

const errBox = document.getElementById("err");
const hudBox = document.getElementById("hud-extra");

function showError(msg) {
    console.error(msg);
    if (errBox) errBox.textContent = String(msg);
}

function resizeCanvas(canvas) {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.floor(canvas.clientWidth * dpr);
    const h = Math.floor(canvas.clientHeight * dpr);
    if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
        return true;
    }
    return false;
}

async function loadGlbIfExists(url) {
    try {
        const r = await fetch(url, { cache: "no-store" });
        if (!r.ok) return null;
        const buf = await r.arrayBuffer();
        return new Uint8Array(buf);
    } catch (_) {
        return null;
    }
}

async function main() {
    await init();
    const canvas = document.getElementById("canvas");
    resizeCanvas(canvas);

    const engine = new Engine("canvas", "webgl2");
    engine.resize();
    engine.set_clear_color(0.04, 0.05, 0.08, 1.0);
    engine.set_light_direction(-0.4, -1.0, -0.3);
    engine.set_light_color(1.0, 0.97, 0.92, 1.2);
    engine.enable_shadows(true);
    engine.set_shadow_map_size(2048);
    engine.set_shadow_extent(10.0, 1.0, 30.0);

    const cubeMesh = engine.add_cube_mesh();
    const sphereMesh = engine.add_sphere_mesh(32);
    const planeMesh = engine.add_plane_mesh(20);

    const checker = engine.add_checkerboard_texture(8);
    const groundMat = engine.add_material(0.9, 0.9, 0.95, 1.0, checker);
    const palette = [
        [0.85, 0.45, 0.95],
        [0.30, 0.85, 0.70],
        [0.95, 0.80, 0.30],
        [0.45, 0.75, 0.95],
        [0.95, 0.55, 0.45],
        [0.75, 0.95, 0.55],
    ];
    const cubeMats = palette.map((c) => engine.add_material(c[0], c[1], c[2], 1.0, -1));
    const sphereMat = engine.add_material(0.95, 0.95, 0.95, 1.0, -1);

    const groundId = engine.add_node(planeMesh, groundMat,
        0, -0.55, 0,  1, 1, 1,  0, 0, 0, 1);
    engine.set_node_shadow(groundId, false, true);

    // Cube grid — many instances to exercise the instanced draw path.
    const grid = 5;
    const homePos = new Map(); // node id -> original [x,y,z]
    for (let z = -grid; z <= grid; ++z) {
        for (let x = -grid; x <= grid; ++x) {
            const mat = cubeMats[(Math.abs(x) + Math.abs(z)) % cubeMats.length];
            const scale = 0.35 + Math.random() * 0.25;
            const py = scale * 0.5 - 0.55 + scale * 0.5;
            const id = engine.add_node(cubeMesh, mat,
                x * 1.1, py, z * 1.1,
                scale, scale, scale,
                0, 0, 0, 1);
            homePos.set(id, [x * 1.1, py, z * 1.1]);
        }
    }
    const sphereId = engine.add_node(sphereMesh, sphereMat,
        0, 0.4, 0,  1.2, 1.2, 1.2,  0, 0, 0, 1);
    homePos.set(sphereId, [0, 0.4, 0]);

    // Optional GLB demo: drop a model into examples/model.glb and it will load.
    const glbBytes = await loadGlbIfExists("./model.glb");
    if (glbBytes) {
        const handles = engine.load_glb(glbBytes);
        for (let i = 0; i < handles.length; i += 2) {
            const id = engine.add_node(handles[i], handles[i + 1],
                0, 0.0, -3,  1, 1, 1,  0, 0, 0, 1);
            homePos.set(id, [0, 0, -3]);
        }
    }

    engine.set_orbit(8.0, 3.5, 0.18);

    let pickedId = -1;
    const pixelOf = (e) => {
        const r = canvas.getBoundingClientRect();
        return [
            (e.clientX - r.left) * (canvas.width / r.width),
            (e.clientY - r.top) * (canvas.height / r.height),
        ];
    };

    canvas.addEventListener("pointermove", (e) => {
        const [px, py] = pixelOf(e);
        engine.handle_pointer(px, py, 0, 0);
    });
    canvas.addEventListener("pointerdown", (e) => {
        const [px, py] = pixelOf(e);
        engine.handle_pointer(px, py, 1, e.button);
        // Restore previously raised node.
        if (pickedId >= 0) {
            const home = homePos.get(pickedId);
            if (home) engine.set_node_translation(pickedId, home[0], home[1], home[2]);
        }
        const id = engine.pick(px, py);
        if (id >= 0 && homePos.has(id)) {
            pickedId = id;
            const h = homePos.get(id);
            engine.set_node_translation(id, h[0], h[1] + 0.6, h[2]);
        } else {
            pickedId = -1;
        }
        if (hudBox) hudBox.textContent = "picked: " + (id >= 0 ? id : "—");
    });
    canvas.addEventListener("pointerup", (e) => {
        const [px, py] = pixelOf(e);
        engine.handle_pointer(px, py, 2, e.button);
    });
    canvas.addEventListener("wheel", (e) => {
        engine.handle_pointer(0, e.deltaY, 3, 0);
        e.preventDefault();
    }, { passive: false });
    window.addEventListener("keydown", (e) => engine.handle_key(e.code, true));
    window.addEventListener("keyup",   (e) => engine.handle_key(e.code, false));

    // Space toggles shadows. O toggles orbit.
    let shadowsOn = true;
    let orbitOn = true;
    window.addEventListener("keydown", (e) => {
        if (e.code === "Space") {
            shadowsOn = !shadowsOn;
            engine.enable_shadows(shadowsOn);
        } else if (e.code === "KeyO") {
            orbitOn = !orbitOn;
            engine.enable_orbit(orbitOn);
        }
    });

    let last = performance.now();
    const frame = (now) => {
        const dt = Math.min((now - last) / 1000, 0.1);
        last = now;
        if (resizeCanvas(canvas)) engine.resize();
        engine.render(dt);
        requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);

    window.addEventListener("resize", () => {
        resizeCanvas(canvas);
        engine.resize();
    });

    window.engine = engine;
}

main().catch(showError);
