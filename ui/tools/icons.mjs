// Extract every lucide icon the old renderer imports (plus extras) into a Rust table.
import fs from "node:fs";
import path from "node:path";
const [oldRoot, outFile, ...extra] = process.argv.slice(2);
const dist = path.join(oldRoot, "node_modules/@lucide/svelte/dist");
const map = new Map();
for (const f of ["icons/index.js", "aliases/aliases.js"]) {
    for (const m of fs.readFileSync(path.join(dist, f), "utf8").matchAll(/default as (\w+) \} from '([^']+)'/g))
        map.set(m[1], path.join(dist, path.dirname(f), m[2]));
}
const names = new Set(extra);
const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).forEach((e) => {
    const p = path.join(d, e.name);
    if (e.isDirectory()) walk(p);
    else if (/\.(svelte|js)$/.test(e.name)) {
        const src = fs.readFileSync(p, "utf8");
        for (const m of src.matchAll(/import\s*\{([^}]+)\}\s*from\s*["']@lucide\/svelte["']/g))
            for (let n of m[1].split(",")) { n = n.trim().split(/\s+as\s+/)[0].trim(); if (n) names.add(n); }
    }
});
walk(path.join(oldRoot, "src/renderer"));
function resolve(file) {
    let src = fs.readFileSync(file, "utf8");
    const re = src.match(/export \{ default \} from "([^"]+)"/);
    if (re) return resolve(path.join(path.dirname(file), re[1]));
    return src;
}
const attr = (o) => Object.entries(o).filter(([k]) => k !== "key").map(([k, v]) => `${k}="${v}"`).join(" ");
let out = "// Generated from @lucide/svelte (ISC). Inner SVG markup on a 24x24 grid.\n// Regenerate with the script described in ui/README.md.\n#![allow(dead_code)]\n";
const consts = [];
for (const n of [...names].sort()) {
    const file = map.get(n);
    if (!file) { console.error("missing", n); continue; }
    const src = resolve(file);
    const m = src.match(/__iconData = (\{.*?\});\n/s);
    const data = JSON.parse(m[1]);
    const inner = data.node.map(([tag, a]) => `<${tag} ${attr(a)}/>`).join("");
    const id = n.replace(/([a-z0-9])([A-Z])/g, "$1_$2").replace(/([A-Z])([A-Z][a-z])/g, "$1_$2").toUpperCase();
    if (consts.includes(id)) continue;
    consts.push(id);
    out += `pub const ${id}: &str = r##"${inner}"##;\n`;
}
fs.writeFileSync(outFile, out);
console.log(consts.length, "icons");
